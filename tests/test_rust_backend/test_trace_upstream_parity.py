# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.render.trace (upstream 5e3dc6c95) against Rust. Python is the oracle.

One call per case, function name in "fn". Values compared exactly.
Inf/nan cross as the strings "inf", "-inf", "nan" in both directions.
"""

from __future__ import annotations

import math
import random

from ezdxf.entities import factory
from ezdxf.lldxf.const import VTX_EXTRA_VERTEX_CREATED, VTX_SPLINE_FRAME_CONTROL_POINT
from ezdxf.math import OCS, BSpline, ConstructionArc, Vec3
from ezdxf.render.trace import CurvedTrace, LinearTrace, TraceBuilder

from ._bridge import assert_parity

PKG = "dxf-tools"
BIN = "tools_runner"

CASES: list[dict] = []
RNG = random.Random(7071)

SPECIAL = ["nan", "inf", "-inf"]
COS45 = math.cos(math.pi / 4)


def _s(x):
    if isinstance(x, str):
        return x
    if isinstance(x, (int,)) and not isinstance(x, bool):
        return x
    if isinstance(x, float):
        if math.isnan(x):
            return "nan"
        if math.isinf(x):
            return "inf" if x > 0 else "-inf"
    return x


def _n(x):
    if x == "nan":
        return float("nan")
    if x == "inf":
        return float("inf")
    if x == "-inf":
        return float("-inf")
    return x


def _nums(v):
    if isinstance(v, list):
        return [_nums(x) for x in v]
    if isinstance(v, tuple):
        return tuple(_nums(x) for x in v)
    if isinstance(v, str):
        return _n(v)
    return v


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v2(v):
    return [_s(float(v[0])), _s(float(v[1]))]


def L2(v):
    return [_s(v.x), _s(v.y)]


def faces2(fs):
    return [[L2(v) for v in f] for f in fs]


def poly2(vs):
    return [L2(v) for v in vs]


def report_linear(t: LinearTrace) -> dict:
    return {
        "len": len(t),
        "stations": [[L2(s.vertex), _s(s.start_width), _s(s.end_width)] for s in t],
        "faces": faces2(t.faces()),
        "polygon": poly2(t.polygon()),
        "hairlines": [poly2(p) for p in t.hairlines()],
    }


def report_curved(t: CurvedTrace) -> dict:
    return {
        "len": len(t),
        "stations": [[L2(s.vertex0), L2(s.vertex1)] for s in t],
        "faces": faces2(t.faces()),
        "polygon": poly2(t.polygon()),
        "hairlines": [poly2(p) for p in t.hairlines()],
    }


def _build_linear(stations):
    t = LinearTrace()
    for s in _nums(stations):
        t.add_station(tuple(s[0]), s[1], s[2] if len(s) > 2 else None)
    return t


def _build_spline(a):
    a = _nums(a)
    sp = BSpline([Vec3(p) for p in a[0]], order=int(a[1]))
    return CurvedTrace.from_spline(sp, a[2], a[3], int(a[4]))


def _build_arc(a):
    a = _nums(a)
    arc = ConstructionArc(tuple(a[0]), a[1], a[2], a[3], is_counter_clockwise=True)
    return CurvedTrace.from_arc(arc, a[4], a[5], int(a[6]))


def _build_builder(a):
    kind, pts, closed, segments, extr, elev = a[0], _nums(a[1]), a[2], int(a[3]), _nums(a[4]), _nums(a[5])
    if kind == "lw":
        e = factory.new("LWPOLYLINE", dxfattribs={"flags": 1 if closed else 0, "elevation": elev})
        e.set_points([tuple(p) for p in pts])
    else:
        e = factory.new("POLYLINE", dxfattribs={"flags": (1 if closed else 0), "elevation": (0.0, 0.0, elev)})
        for p in pts:
            if len(p) >= 6:
                x, y, sw, ew, bulge, flags = p[:6]
            else:
                x, y, sw, ew, bulge = p[:5]
                flags = 0
            e.append_vertex((x, y, elev), dxfattribs={"start_width": sw, "end_width": ew, "bulge": bulge, "flags": int(flags)})
    return TraceBuilder.from_polyline(e, segments=segments), OCS(Vec3(extr)), elev


def _linear_faces(a):
    return {"faces": faces2(_build_linear(a[0]).faces())}


def _linear_polygon(a):
    return {"polygon": poly2(_build_linear(a[0]).polygon())}


def _linear_hairlines(a):
    return {"hairlines": [poly2(p) for p in _build_linear(a[0]).hairlines()]}


def _spline_faces(a):
    return {"faces": faces2(_build_spline(a).faces())}


def _spline_polygon(a):
    return {"polygon": poly2(_build_spline(a).polygon())}


def _spline_hairlines(a):
    return {"hairlines": [poly2(p) for p in _build_spline(a).hairlines()]}


def _arc_faces(a):
    return {"faces": faces2(_build_arc(a).faces())}


def _arc_polygon(a):
    return {"polygon": poly2(_build_arc(a).polygon())}


def _arc_hairlines(a):
    return {"hairlines": [poly2(p) for p in _build_arc(a).hairlines()]}


def _polyline_faces(a):
    tb, _, _ = _build_builder(a)
    return {"faces": faces2(tb.faces())}


def _polyline_faces_wcs(a):
    tb, ocs, elev = _build_builder(a)
    return {"faces": [[[ _s(v.x), _s(v.y), _s(v.z)] for v in f] for f in tb.faces_wcs(ocs, elev)]}


def _polyline_polygons(a):
    tb, _, _ = _build_builder(a)
    return {"polygons": [poly2(p) for p in tb.polygons()]}


def _polyline_polygons_wcs(a):
    tb, ocs, elev = _build_builder(a)
    return {"polygons": [[[ _s(v.x), _s(v.y), _s(v.z)] for v in p] for p in tb.polygons_wcs(ocs, elev)]}


def _polyline_hairlines(a):
    tb, _, _ = _build_builder(a)
    return {"hairlines": [poly2(p) for p in tb.hairlines()]}


def _polyline_virtual_entities(a):
    tb, ocs, elev = _build_builder(a)
    dxftype = a[6]
    ents = list(tb.virtual_entities(dxftype=dxftype, dxfattribs=None, doc=None))
    out = []
    for e in ents:
        d = {"type": e.dxftype()}
        for name in ("vtx0", "vtx1", "vtx2", "vtx3"):
            v = e.dxf.get(name)
            d[name] = [_s(v.x), _s(v.y), _s(v.z)]
        out.append(d)
    return {"entities": out}


DISPATCH = {
    "linear_faces": _linear_faces,
    "linear_polygon": _linear_polygon,
    "linear_hairlines": _linear_hairlines,
    "spline_faces": _spline_faces,
    "spline_polygon": _spline_polygon,
    "spline_hairlines": _spline_hairlines,
    "arc_faces": _arc_faces,
    "arc_polygon": _arc_polygon,
    "arc_hairlines": _arc_hairlines,
    "polyline_faces": _polyline_faces,
    "polyline_faces_wcs": _polyline_faces_wcs,
    "polyline_polygons": _polyline_polygons,
    "polyline_polygons_wcs": _polyline_polygons_wcs,
    "polyline_hairlines": _polyline_hairlines,
    "polyline_virtual_entities": _polyline_virtual_entities,
}


def python_expected(c: dict):
    fn = c["fn"]
    try:
        return DISPATCH[fn](c["args"])
    except Exception as e:
        return {"error": type(e).__name__}


def expected(case):
    return python_expected(case)


def lin(stations):
    for fn in ("linear_faces", "linear_polygon", "linear_hairlines"):
        case(fn, stations)


# no / one / two stations
lin([])
lin([[[0, 0], 1, 1]])
lin([[[0, 0], 1, 1], [[2, 0], 1, 1]])

# many stations, open
lin([[[0, 0], 1, 1], [[1, 0], 1, 1], [[2, 0.5], 1, 1], [[3, 0], 1, 1], [[4, 0], 1, 1]])

# closed
lin([[[0, 0], 1, 1], [[2, 0], 1, 1], [[2, 2], 1, 1], [[0, 2], 1, 1], [[0, 0], 1, 1]])

# width 0 at one end, both, middle
lin([[[0, 0], 0, 1], [[2, 0], 1, 1], [[4, 0], 1, 1]])
lin([[[0, 0], 0, 0], [[2, 0], 1, 1], [[4, 0], 0, 0]])
lin([[[0, 0], 1, 1], [[2, 0], 0, 0], [[4, 0], 1, 1]])
lin([[[0, 0], 1, 0], [[2, 0], 0, 1], [[4, 0], 1, 0]])

# widths ratio just below and above cos(45 degrees)
W = 10.0
just_above = W * (COS45 + 1e-6)
just_below = W * (COS45 - 1e-6)
lin([[[0, 0], W, W], [[2, 0], W, W], [[3, 1], W, W]])
lin([[[0, 0], W, W], [[2, 0], W, just_above], [[3, 1], just_above, just_above]])
lin([[[0, 0], W, W], [[2, 0], W, just_below], [[3, 1], just_below, just_below]])
lin([[[0, 0], W, W], [[2, 0], W, just_above], [[4, 0], just_above, just_above]])
lin([[[0, 0], W, W], [[2, 0], W, just_below], [[4, 0], just_below, just_below]])

# bends exactly 0,45,90,135,180 and close
def bend(deg, delta=0.0):
    a = math.radians(deg + delta)
    # direction goes along +x then turns by deg
    return [[[0, 0], 1, 1], [[2, 0], 1, 1], [[2 + 2 * math.cos(math.pi - a), 2 * math.sin(math.pi - a)], 1, 1]]

for deg in (0, 45, 90, 135, 180):
    lin(bend(deg, 0.0))
    lin(bend(deg, 1e-7))
    lin(bend(deg, -1e-7))

# equal points, collinear points, U-turn
lin([[[1, 1], 1, 1], [[1, 1], 2, 2], [[2, 2], 1, 1]])
lin([[[0, 0], 1, 1], [[1, 0], 1, 1], [[2, 0], 1, 1], [[3, 0], 1, 1]])
lin([[[0, 0], 1, 1], [[2, 0], 1, 1], [[0, 0], 1, 1]])

# coordinates around 1e6 and 1e9
lin([[[1e6, 1e6], 1, 1], [[1e6 + 10, 1e6], 1, 1], [[1e6 + 10, 1e6 + 10], 1, 1]])
lin([[[1e9, 1e9], 2, 2], [[1e9 + 5, 1e9], 2, 2], [[1e9 + 5, 1e9 + 5], 2, 2], [[1e9, 1e9], 2, 2]])

# negative widths
lin([[[0, 0], -1, -1], [[2, 0], -1, -1], [[4, 1], -1, -1]])
lin([[[0, 0], -1, 1], [[2, 0], 1, -1], [[4, 0], -1, 1]])

# nan/inf in one coordinate or width at a time
for bad in SPECIAL:
    lin([[[bad, 0], 1, 1], [[1, 0], 1, 1]])
    lin([[[0, bad], 1, 1], [[1, 0], 1, 1]])
    lin([[[0, 0], bad, 1], [[1, 0], 1, 1]])
    lin([[[0, 0], 1, bad], [[1, 0], 1, 1]])

# regressions: -inf width at a middle joint must not be treated as close
lin([[[0, 0], 0.5, "-inf"], [[2, 0], 2.0, 0.5], [[4, 0], 0.5, 2.0]])
lin([[[9.891480876466684, 2.536691862296152], -1.6242358271485058, 2.4735963506691334],
     [[4.652753784700588, 7.700724682110906], 0.5919140997366599, -1.4817795561577511],
     [[-1.1414928510849247, -3.796998369999174], 1.3447218725231154, 0.8609305318229739],
     [[-4.619753828245252, 2.4567842026338766], -0.6527967179527643, "-inf"],
     [[-6.947043761308818, -0.030675836774047838], -1.7420097884471875, -1.289171654000417],
     [[-9.87657578697754, -2.2817810554579125], -1.452116642050496, -1.8065928274995817],
     [[7.7827605178079935, 9.843571790847513], 1.6812940468030768, 0.8498234157590376],
     [[3.1196220225472366, -5.415004428519296], 0.7846910844592592, -0.297006472843929]])
# regression: NaN width must not be treated as a hairline by Rust f64::max
lin([[[0, 0], "nan", 0], [[1, 0], 1, 1]])

# more linear hand-written
lin([[[0, 0], 0.5, 2.0], [[2, 0], 2.0, 0.5], [[4, 0], 0.5, 2.0]])
lin([[[0, 0], 1, 1], [[1, 0.0001], 1, 1], [[2, 0], 1, 1]])
lin([[[0, 0], 1, 1], [[1, 0], 1, 1], [[1, 1], 1, 1]])  # 90 deg
lin([[[0, 0], 2, 2], [[1, 0], 2, 1], [[2, 0], 1, 1]])  # collinear width change
# closed with width change at closing joint
lin([[[0, 0], 1, 2], [[2, 0], 2, 2], [[2, 2], 2, 1], [[0, 2], 1, 1], [[0, 0], 1, 2]])
# nearly parallel / very small bend
lin([[[100, 0], 30, 30], [[100000, 0], 30, 30], [[0, 0.001], 30, 30]])

# random linear
for i in range(15):
    n = RNG.choice([0, 1, 2, 3, 5, 8])
    st = []
    for _ in range(n):
        st.append([[RNG.uniform(-10, 10), RNG.uniform(-10, 10)], RNG.uniform(-2, 3), RNG.uniform(-2, 3)])
    if n > 2 and RNG.random() < 0.3:
        st.append([list(st[0][0]), st[0][1], st[0][2]])
    lin(st)

# random linear with large coords
for base in (1e6, 1e9):
    for i in range(3):
        st = [[[base + RNG.uniform(-5, 5), base + RNG.uniform(-5, 5)], RNG.uniform(0, 2), RNG.uniform(0, 2)] for _ in range(4)]
        lin(st)


def spl(cps, order, sw, ew, segs):
    for fn in ("spline_faces", "spline_polygon", "spline_hairlines"):
        case(fn, cps, order, sw, ew, segs)


# basic splines
spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 1, 1, 10)
spl([[0, 0, 0], [1, 2, 0], [3, 2, 0], [4, 0, 0], [6, 1, 0]], 4, 0.5, 2, 7)
spl([[0, 0, 0], [1, 2, 5], [3, 2, 1]], 3, 1, 1, 4)
# width 0 at one end, both, middle-ish (start/end)
spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 0, 1, 10)
spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 1, 0, 10)
spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 0, 0, 10)
# segments -1,0,1,2,16
for segs in (-1, 0, 1, 2, 16):
    spl([[0, 0, 0], [1, 1, 0], [2, -1, 0], [3, 0, 0]], 3, 1, 1, segs)
# negative widths
spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, -1, -2, 8)
# large coords
spl([[1e6, 1e6, 0], [1e6 + 1, 1e6 + 2, 0], [1e6 + 3, 1e6 - 1, 0], [1e6 + 4, 1e6, 0]], 3, 1, 1, 10)
spl([[1e9, 1e9, 0], [1e9 + 1, 1e9 + 2, 0], [1e9 + 3, 1e9 - 1, 0], [1e9 + 4, 1e9, 0]], 3, 1, 1, 10)
# collinear / equal points
spl([[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]], 3, 1, 1, 8)
spl([[1, 1, 0], [1, 1, 0], [2, 2, 0], [3, 3, 0]], 3, 1, 1, 8)
# nan/inf in one coordinate or width at a time
for bad in SPECIAL:
    spl([[bad, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 1, 1, 8)
    spl([[0, bad, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 1, 1, 8)
    spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, bad, 1, 8)
    spl([[0, 0, 0], [1, 1, 0], [2, 0, 0], [3, 1, 0]], 3, 1, bad, 8)
# order 2
spl([[0, 0, 0], [1, 2, 0], [2, 0, 0]], 2, 1, 1, 8)

# random splines
for i in range(15):
    n = RNG.choice([3, 4, 5, 6])
    order = RNG.choice([2, 3, 4])
    if order > n:
        order = n
    cps = [[RNG.uniform(-5, 5), RNG.uniform(-5, 5), RNG.uniform(-2, 2)] for _ in range(n)]
    spl(cps, order, RNG.uniform(-1, 2), RNG.uniform(-1, 2), RNG.choice([-1, 0, 1, 2, 8, 16]))


def arc(center, radius, start, end, sw, ew, segs):
    for fn in ("arc_faces", "arc_polygon", "arc_hairlines"):
        case(fn, center, radius, start, end, sw, ew, segs)


# basic arcs
arc([0, 0], 1, 0, 90, 1, 1, 64)
arc([1, 2], 2.5, 30, 300, 0.5, 2, 16)
arc([1, 2], 2.5, 300, 30, 0.5, 2, 16)
arc([0, 0], 1, 0, 360, 1, 0, 8)
arc([0, 0], 1, 0, 1, 1, 1, 64)
# width 0 at one end, both
arc([0, 0], 2, 0, 180, 0, 1, 16)
arc([0, 0], 2, 0, 180, 1, 0, 16)
arc([0, 0], 2, 0, 180, 0, 0, 16)
# segments -1,0,1,2,16
for segs in (-1, 0, 1, 2, 16):
    arc([0, 0], 3, 10, 200, 1, 1, segs)
# negative widths
arc([0, 0], 2, 0, 90, -1, -2, 16)
# large coords
arc([1e6, 1e6], 10, 0, 270, 1, 2, 16)
arc([1e9, 1e9], 100, 45, 135, 2, 1, 16)
# exact angles 0,45,90,135,180 and close
for ang in (0, 45, 90, 135, 180):
    arc([0, 0], 5, 0, ang, 1, 1, 16)
    arc([0, 0], 5, 0, ang + 1e-7, 1, 1, 16)
    arc([0, 0], 5, 0, ang - 1e-7, 1, 1, 16)
# radius 0 and negative
arc([0, 0], 0, 0, 90, 1, 1, 64)
arc([0, 0], -1, 0, 90, 1, 1, 64)
# equal start/end
arc([0, 0], 1, 10, 10, 1, 1, 64)
# nan/inf in one coordinate or width at a time
for bad in SPECIAL:
    arc([bad, 0], 1, 0, 90, 1, 1, 16)
    arc([0, bad], 1, 0, 90, 1, 1, 16)
    arc([0, 0], bad, 0, 90, 1, 1, 16)
    arc([0, 0], 1, bad, 90, 1, 1, 16)
    arc([0, 0], 1, 0, bad, 1, 1, 16)
    arc([0, 0], 1, 0, 90, bad, 1, 16)
    arc([0, 0], 1, 0, 90, 1, bad, 16)

# random arcs
for i in range(15):
    arc([RNG.uniform(-5, 5), RNG.uniform(-5, 5)], RNG.uniform(-2, 5), RNG.uniform(-360, 360),
        RNG.uniform(-360, 360), RNG.uniform(-1, 2), RNG.uniform(-1, 2), RNG.choice([-1, 0, 1, 2, 8, 16, 64]))


def poly(kind, points, closed, segments, extrusion, elevation, dxftype="SOLID"):
    args = [kind, points, closed, segments, extrusion, elevation]
    case("polyline_faces", *args)
    case("polyline_faces_wcs", *args)
    case("polyline_polygons", *args)
    case("polyline_polygons_wcs", *args)
    case("polyline_hairlines", *args)
    case("polyline_virtual_entities", *args, dxftype)


# basic lw
Z = [0, 0, 1]
poly("lw", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0]], False, 16, Z, 0)
poly("lw", [[0, 0, 1, 1, 0], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0], [0, 3, 1, 1, 0]], True, 16, Z, 0)
# 2d polyline basic
poly("poly2d", [[0, 0, 1, 1, 0, 0], [4, 0, 1, 1, 0, 0], [4, 3, 1, 1, 0, 0]], False, 16, Z, 0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [4, 0, 1, 1, 0, 0], [4, 3, 1, 1, 0, 0], [0, 3, 1, 1, 0, 0]], True, 16, Z, 0)

# bulges 0,1,-1,small,large
for bulge in (0, 1, -1, 1e-9, 1e9):
    poly("lw", [[0, 0, 1, 1, bulge], [4, 0, 1, 1, 0], [4, 3, 1, 1, 0]], False, 16, Z, 0)
    poly("poly2d", [[0, 0, 1, 1, bulge, 0], [4, 0, 1, 1, 0, 0], [4, 3, 1, 1, 0, 0]], False, 16, Z, 0)

# flags for extra vertices and spline frame control points (2D POLYLINE)
# authoritative upstream values: VTX_EXTRA_VERTEX_CREATED=1, VTX_SPLINE_FRAME_CONTROL_POINT=16
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, 0], [2, 0, 1, 1, 0, 0], [3, 1, 1, 1, 0, 0]], False, 8, Z, 0)  # control: no flags
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, VTX_EXTRA_VERTEX_CREATED], [2, 0, 1, 1, 0, 0], [3, 1, 1, 1, 0, 0]], False, 8, Z, 0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, VTX_SPLINE_FRAME_CONTROL_POINT], [2, 0, 1, 1, 0, 0], [3, 1, 1, 1, 0, 0]], False, 8, Z, 0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, VTX_EXTRA_VERTEX_CREATED | VTX_SPLINE_FRAME_CONTROL_POINT], [2, 0, 1, 1, 0, 0], [3, 1, 1, 1, 0, 0]], False, 8, Z, 0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, VTX_EXTRA_VERTEX_CREATED], [2, 0, 1, 1, 0, VTX_SPLINE_FRAME_CONTROL_POINT], [3, 1, 1, 1, 0, 0]], True, 8, Z, 0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, 64], [2, 0, 1, 1, 0, 0], [3, 1, 1, 1, 0, 0]], False, 8, Z, 0)  # unrelated bit, kept (must not be filtered)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [1, 1, 1, 1, 0, VTX_SPLINE_FRAME_CONTROL_POINT], [2, 0, 1, 1, 0, 64], [3, 1, 1, 1, 0, 0]], True, 8, Z, 0)  # meaningful + unrelated bit

# segments -1,0,1,2,16
for segs in (-1, 0, 1, 2, 16):
    poly("lw", [[0, 0, 1, 2, 0.5], [4, 0, 1, 1, 0], [4, 3, 2, 2, -0.7]], False, segs, Z, 0)

# extrusion other than z-axis, null extrusion, elevation
poly("lw", [[0, 0, 1, 1, 0], [2, 0, 1, 1, 0], [2, 2, 1, 1, 0]], True, 16, [1, 1, 1], 2.5)
poly("lw", [[0, 0, 1, 1, 0], [2, 0, 1, 1, 0], [2, 2, 1, 1, 0]], True, 16, [0, 0, 0], 0)  # null extrusion
poly("poly2d", [[0, 0, 1, 1, 0, 0], [2, 0, 1, 1, 0, 0], [2, 2, 1, 1, 0, 0]], True, 16, [0, 1, 0], 3.0)
poly("poly2d", [[0, 0, 1, 1, 0, 0], [2, 0, 1, 1, 0, 0], [2, 2, 1, 1, 0, 0]], False, 16, [0, 0, 0], 1.0)

# dxftype for virtual_entities: SOLID, TRACE, 3DFACE, POLYLINE, POLYFACE, and one that doesn't exist
for dt in ("SOLID", "TRACE", "3DFACE", "POLYLINE", "POLYFACE", "NOPE"):
    poly("lw", [[0, 0, 1, 1, 0], [3, 0, 1, 1, 0], [3, 2, 1, 1, 0]], False, 8, Z, 0, dxftype=dt)

# width 0 at one end, both, middle
poly("lw", [[0, 0, 0, 1, 0], [2, 0, 1, 0, 0], [4, 0, 0, 0, 0]], False, 16, Z, 0)
poly("poly2d", [[0, 0, 0, 0, 0, 0], [2, 0, 1, 1, 0, 0], [4, 0, 0, 0, 0, 0]], False, 16, Z, 0)

# negative widths
poly("lw", [[0, 0, -1, -1, 0], [2, 0, -1, -1, 0], [4, 1, -1, -1, 0]], False, 16, Z, 0)

# closed and open, many stations
poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0.5, 1, 1, 0], [3, 0, 1, 1, 0], [4, 0, 1, 1, 0]], False, 16, Z, 0)
poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [1, 1, 1, 1, 0], [0, 1, 1, 1, 0], [0, 0, 1, 1, 0]], True, 16, Z, 0)

# equal points / collinear / U-turn
poly("lw", [[1, 1, 1, 1, 0], [1, 1, 2, 2, 0], [2, 2, 1, 1, 0]], False, 16, Z, 0)
poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0, 1, 1, 0], [3, 0, 1, 1, 0]], False, 16, Z, 0)
poly("lw", [[0, 0, 1, 1, 0], [2, 0, 1, 1, 0], [0, 0, 1, 1, 0]], False, 16, Z, 0)

# large coords
poly("lw", [[1e6, 1e6, 1, 1, 0], [1e6 + 10, 1e6, 1, 1, 0], [1e6 + 10, 1e6 + 10, 1, 1, 0]], True, 16, Z, 0)
poly("poly2d", [[1e9, 1e9, 1, 1, 0, 0], [1e9 + 5, 1e9, 1, 1, 0, 0], [1e9 + 5, 1e9 + 5, 1, 1, 0, 0]], False, 16, Z, 0)

# nan/inf in one coordinate or width at a time
for bad in SPECIAL:
    poly("lw", [[bad, 0, 1, 1, 0], [1, 0, 1, 1, 0]], False, 16, Z, 0)
    poly("lw", [[0, bad, 1, 1, 0], [1, 0, 1, 1, 0]], False, 16, Z, 0)
    poly("lw", [[0, 0, bad, 1, 0], [1, 0, 1, 1, 0]], False, 16, Z, 0)
    poly("lw", [[0, 0, 1, bad, 0], [1, 0, 1, 1, 0]], False, 16, Z, 0)
    poly("lw", [[0, 0, 1, 1, bad], [1, 0, 1, 1, 0]], False, 16, Z, 0)

# more virtual_entities dxftypes / error cases
for dt in ("NOPE", "POLYFACE", "POLYLINE"):
    poly("poly2d", [[0, 0, 1, 1, 0, 0], [2, 0, 1, 1, 0, 0], [2, 2, 1, 1, 0, 0]], True, 8, Z, 0, dxftype=dt)

# empty / single point polylines
poly("lw", [], False, 8, Z, 0)
poly("lw", [], True, 8, Z, 0)
poly("lw", [[0, 0, 1, 1, 0]], False, 8, Z, 0)
poly("poly2d", [], False, 8, Z, 0)

# random polylines
for i in range(10):
    n = RNG.choice([2, 3, 4, 6])
    pts = [[RNG.uniform(-5, 5), RNG.uniform(-5, 5), RNG.uniform(0, 2), RNG.uniform(0, 2),
            RNG.choice([0, 0, 1, -1, 0.5, -0.5])] for _ in range(n)]
    kind = RNG.choice(["lw", "poly2d"])
    if kind == "poly2d":
        pts = [p + [RNG.choice([0, 0, 16, 64])] for p in pts]
    extr = RNG.choice([Z, [1, 1, 1], [0, 1, 0], [0, 0, 0]])
    poly(kind, pts, RNG.random() < 0.5, RNG.choice([-1, 0, 1, 2, 16]), extr, RNG.uniform(-2, 2),
         RNG.choice(["SOLID", "TRACE", "3DFACE"]))

# random with large coords
for base in (1e6, 1e9):
    pts = [[base + i, base, 1, 1, 0] for i in range(3)]
    poly("lw", pts, False, 16, Z, 0)
    pts2 = [[base + i, base, 1, 1, 0, 0] for i in range(3)]
    poly("poly2d", pts2, True, 16, Z, base)

# nan/inf in elevation/extrusion for polylines
for bad in SPECIAL:
    poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0, 1, 1, 0]], False, 16, Z, bad)
    poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0, 1, 1, 0]], False, 16, [bad, 0, 1], 0)
    poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0, 1, 1, 0]], False, 16, [0, bad, 1], 0)
    poly("lw", [[0, 0, 1, 1, 0], [1, 0, 1, 1, 0], [2, 0, 1, 1, 0]], False, 16, [0, 0, bad], 0)


def test_trace_upstream_match_python(tmp_path):
    assert_parity(CASES, python_expected, tmp_path, PKG, BIN)
