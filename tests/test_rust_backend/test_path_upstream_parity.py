# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream path/commands rules (5e3dc6c95) against Rust.

Covers segment checks, nan/inf in every kind of vertex, empty/single-point/
multi-path behavior, reversing, closing, sub-paths, transform, and the new
offset curve points. Compare exactly, without tolerances.

Also covers path tools, shapes, and converter functions (one call per case).
"""

from __future__ import annotations

import math
import random

from ezdxf.math import OCS, Matrix44, Vec3
from ezdxf.path import Path

from ._bridge import assert_parity
from . import test_path_tools_parity as _tools_mod
from . import test_path_shapes_parity as _shapes_mod
from . import test_path_entity_convert_parity as _conv_mod

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


def v(p) -> list[float]:
    return [float(c) for c in p]


def enc_tok(x: float):
    if math.isnan(x):
        return "nan"
    if math.isinf(x):
        return "inf" if x > 0 else "-inf"
    return float(x)


def vtok(p) -> list:
    return [enc_tok(float(c)) for c in p]


def enc(path: Path) -> dict:
    cmds = []
    for e in path.commands():
        t = int(e.type)
        if t in (1, 4):
            cmds.append([t, v(e.end)])
        elif t == 2:
            cmds.append([t, v(e.end), v(e.ctrl)])
        else:
            cmds.append([t, v(e.end), v(e.ctrl1), v(e.ctrl2)])
    return {"start": v(path.start), "commands": cmds}


def num(x):
    if x == "nan":
        return float("nan")
    if x == "inf":
        return float("inf")
    if x == "-inf":
        return float("-inf")
    return x


def nvec(v):
    return [num(x) for x in v]


def nmat(m):
    return [num(x) for x in m]


def dec(d: dict) -> Path:
    p = Path(nvec(d["start"]))
    for c in d["commands"]:
        t = c[0]
        if t == 1:
            p.line_to(nvec(c[1]))
        elif t == 4:
            p.move_to(nvec(c[1]))
        elif t == 2:
            p.curve3_to(nvec(c[1]), nvec(c[2]))
        else:
            p.curve4_to(nvec(c[1]), nvec(c[2]), nvec(c[3]))
    return p


def run_script(start, ops):
    out: list = []
    try:
        path = Path(nvec(start))
        for op in ops:
            name, a = op[0], op[1:]
            if name == "line_to":
                path.line_to(nvec(a[0]))
            elif name == "move_to":
                path.move_to(nvec(a[0]))
            elif name == "curve3_to":
                path.curve3_to(nvec(a[0]), nvec(a[1]))
            elif name == "curve4_to":
                path.curve4_to(nvec(a[0]), nvec(a[1]), nvec(a[2]))
            elif name == "close":
                path.close()
            elif name == "close_sub_path":
                path.close_sub_path()
            elif name == "start":
                path.start = nvec(a[0])
            elif name == "append_path":
                path.append_path(dec(a[0]))
            elif name == "extend_multi_path":
                path.extend_multi_path(dec(a[0]))
            elif name == "to_wcs":
                path.to_wcs(OCS(nvec(a[0])), num(a[1]))
            elif name == "transform":
                path = path.transform(Matrix44(nmat(a[0])))
            elif name == "reversed":
                path = path.reversed()
            elif name == "clockwise":
                path = path.clockwise()
            elif name == "counter_clockwise":
                path = path.counter_clockwise()
            elif name == "is_closed":
                out.append(path.is_closed)
            elif name == "has_lines":
                out.append(path.has_lines)
            elif name == "has_curves":
                out.append(path.has_curves)
            elif name == "has_sub_paths":
                out.append(path.has_sub_paths)
            elif name == "has_cw":
                out.append(path.has_clockwise_orientation())
            elif name == "len":
                out.append(len(path))
            elif name == "start_q":
                out.append(v(path.start))
            elif name == "end_q":
                out.append(v(path.end))
            elif name == "control_vertices":
                out.append([v(p) for p in path.control_vertices()])
            elif name == "command_codes":
                out.append([int(c) for c in path.command_codes()])
            elif name == "bbox":
                b = path.bbox()
                out.append([v(b.extmin), v(b.extmax)] if b.has_data else None)
            elif name == "approximate":
                out.append([v(p) for p in path.approximate(a[0])])
            elif name == "flattening":
                out.append([v(p) for p in path.flattening(num(a[0]), a[1])])
            elif name == "sub_paths":
                out.append([enc(p) for p in path.sub_paths()])
            else:
                raise AssertionError(name)
    except Exception as e:
        return {"error": type(e).__name__}
    return {"path": enc(path), "out": out}


TOOLS_FNS = {
    "to_multi_path", "single_paths", "transform_paths", "transform_paths_to_ocs",
    "bbox", "precise_bbox", "fit_paths_into_box", "have_close_control_vertices",
    "lines_to_curve3", "lines_to_curve4", "fillet", "polygonal_fillet",
    "chamfer", "chamfer2", "triangulate", "triangulate_set", "is_rectangular",
    "add_bezier4p", "add_bezier3p", "cubic_bezier_bbox", "quadratic_bezier_bbox",
    "reverse_bezier_curves", "add_ellipse", "add_2d_polyline",
}
SHAPES_FNS = {
    "from_vertices", "unit_circle", "wedge", "elliptic_transformation",
    "basic_transformation", "rect", "ngon", "star", "gear", "add_spline",
    "bezier_decomposition", "cubic_bezier_approximation", "helix",
}
CONVERTER_FNS = {
    "to_lwpolylines", "to_polylines2d", "to_polylines3d", "to_lines",
    "to_hatches", "to_mpolygons", "to_bsplines_and_vertices",
    "to_splines_and_polylines", "make_path",
}


def _add_ellipse_expected(c: dict):
    from ezdxf.math import ConstructionEllipse
    from ezdxf.path import tools as ptools
    a = c["args"]
    p = dec(a[0])
    e = a[1]
    ellipse = ConstructionEllipse(
        center=e["center"],
        major_axis=e["major_axis"],
        ratio=e["ratio"],
        start_param=e.get("start_param", 0.0),
        end_param=e.get("end_param", math.tau),
        extrusion=e.get("extrusion", (0, 0, 1)),
    )
    ptools.add_ellipse(p, ellipse, segments=a[2], reset=a[3])
    return enc(p)


def _add_2d_polyline_expected(c: dict):
    from ezdxf.math import OCS as _OCS
    from ezdxf.path import tools as ptools
    a = c["args"]
    p = dec(a[0])
    points = a[1]
    close = a[2]
    ocs = _OCS(a[3])
    elevation = a[4]
    segments = a[5] if len(a) > 5 else 1
    ptools.add_2d_polyline(p, points, close, ocs, elevation, segments=segments)
    return enc(p)


def _converter_expected(c: dict):
    # converter cases store original names/opts in _conv meta
    meta = c.get("_conv")
    if meta is None:
        # wired form: args = [paths_enc, opts]
        meta = {"fn": c["fn"], "names": c.get("names"), "opts": c["args"][1] if len(c.get("args",[]))>1 else {}, "paths_enc": c["args"][0] if c.get("args") else []}
    if meta.get("names") is not None:
        orig = {"fn": c["fn"], "names": meta["names"], "opts": meta.get("opts", {})}
        return _conv_mod.expected(orig)
    # make_path cases handled separately
    return _make_path_expected(c)


def _make_path_expected(c: dict):
    from ezdxf.path import make_path
    spec = c["args"][0]
    kind = spec["kind"]
    kwargs = spec.get("kwargs", {})
    try:
        if kind == "line":
            from ezdxf.entities import Line
            e = Line.new(dxfattribs=spec["dxf"])
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "arc":
            from ezdxf.entities import Arc
            e = Arc.new(dxfattribs=spec["dxf"])
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "circle":
            from ezdxf.entities import Circle
            e = Circle.new(dxfattribs=spec["dxf"])
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "ellipse":
            from ezdxf.entities import Ellipse
            e = Ellipse.new(dxfattribs=spec["dxf"])
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "lwpolyline":
            from ezdxf.entities import LWPolyline
            e = LWPolyline.new(dxfattribs=spec.get("dxf", {}))
            e.closed = spec.get("closed", False)
            e.set_points(spec["points"], format="xyseb")
            if "elevation" in spec:
                e.dxf.elevation = spec["elevation"]
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "polyline2d":
            from ezdxf.entities import Polyline
            e = Polyline.new(dxfattribs=spec.get("dxf", {}))
            e.dxf.flags = e.dxf.flags | 0
            for pt in spec.get("points", []):
                e.append_vertex(pt[:2], dxfattribs={"bulge": pt[2] if len(pt)>2 else 0.0})
            if spec.get("closed"):
                e.close(True)
            if "elevation" in spec:
                e.dxf.elevation = spec["elevation"]
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "polyline3d":
            from ezdxf.entities import Polyline
            e = Polyline.new(dxfattribs={"flags": spec.get("flags", 8)})
            for pt in spec.get("points", []):
                e.append_vertex(pt, dxfattribs={})
            if spec.get("closed"):
                e.close(True)
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "spline":
            from ezdxf.entities import Spline
            e = Spline.new(dxfattribs=spec.get("dxf", {}))
            if "control_points" in spec:
                e.control_points = spec["control_points"]
            if "knots" in spec:
                e.knots = spec["knots"]
            if "degree" in spec:
                e.dxf.degree = spec["degree"]
            if spec.get("closed"):
                e.closed = True
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "solid":
            from ezdxf.entities import Solid
            e = Solid.new(dxfattribs={"vtx0": spec["vtx"][0], "vtx1": spec["vtx"][1], "vtx2": spec["vtx"][2], "vtx3": spec["vtx"][3]})
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "trace":
            from ezdxf.entities import Trace
            e = Trace.new(dxfattribs={"vtx0": spec["vtx"][0], "vtx1": spec["vtx"][1], "vtx2": spec["vtx"][2], "vtx3": spec["vtx"][3]})
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "3dface":
            from ezdxf.entities import Face3d
            e = Face3d.new(dxfattribs={"vtx0": spec["vtx"][0], "vtx1": spec["vtx"][1], "vtx2": spec["vtx"][2], "vtx3": spec["vtx"][3]})
            p = make_path(e, **kwargs)
            return enc(p)
        if kind == "helix":
            from ezdxf.entities import Helix
            e = Helix.new()
            for k,v in spec.get("dxf",{}).items():
                e.dxf.__setattr__(k, v)
            p = make_path(e, **kwargs)
            return enc(p)
    except Exception as e:
        return {"error": type(e).__name__}
    return {"error": "NotImplemented"}


def expected(c: dict):
    fn = c["fn"]
    if fn == "path":
        return run_script(*c["args"])
    if fn == "add_ellipse":
        try:
            return _add_ellipse_expected(c)
        except Exception as e:
            return {"error": type(e).__name__}
    if fn == "add_2d_polyline":
        try:
            return _add_2d_polyline_expected(c)
        except Exception as e:
            return {"error": type(e).__name__}
    if fn in TOOLS_FNS:
        return _tools_mod.expected(c)
    if fn in SHAPES_FNS:
        return _shapes_mod.expected(c)
    if fn in CONVERTER_FNS:
        return _converter_expected(c)
    raise AssertionError(fn)


def mat(m: Matrix44) -> list[float]:
    return [float(x) for x in m]


QUERIES = [
    ["is_closed"], ["has_lines"], ["has_curves"], ["has_sub_paths"], ["len"],
    ["start_q"], ["end_q"], ["control_vertices"], ["command_codes"], ["bbox"],
    ["approximate", 4], ["flattening", 0.1, 4], ["sub_paths"],
    # error queries last: first error aborts script
    ["approximate", 0], ["flattening", 0.0, 4],
]


def S(start, *ops):
    case("path", start, list(ops) + QUERIES)


SQUARE = [["line_to", [1, 0, 0]], ["line_to", [1, 1, 0]], ["line_to", [0, 1, 0]]]

# --- empty / single point / basic
S([0, 0, 0])
S([1, 2, 3])
S([0, 0, 0], ["start", [3, 3, 3]])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["start", [3, 3, 3]])
S([0, 0, 0], ["move_to", [5, 5, 5]])
S([0, 0, 0], ["move_to", [5, 5, 5]], ["move_to", [6, 6, 6]])

# --- closing
S([0, 0, 0], *SQUARE, ["close"], ["close"])
S([0, 0, 0], *SQUARE, ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["close_sub_path"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["close_sub_path"])

# --- reversing
S([0, 0, 0], *SQUARE, ["reversed"])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["reversed"])
S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["reversed"])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["move_to", [6, 6, 0]], ["reversed"])

# --- sub-paths / multi-paths
MP = [["line_to", [1, 0, 0]], ["move_to", [5, 5, 0]], ["line_to", [6, 5, 0]], ["curve3_to", [7, 7, 0], [7, 5, 0]]]
S([0, 0, 0], *MP)
S([0, 0, 0], *MP, ["close_sub_path"], ["close_sub_path"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["reversed"], ["sub_paths"])
S([0, 0, 0], *MP, ["move_to", [9, 9, 9]], ["move_to", [8, 8, 8]], ["sub_paths"])

# --- transform
S([1, 2, 3], *MP, ["transform", mat(Matrix44.translate(1, 2, 3))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.scale(2, 3, 4))])
S([1, 2, 3], *MP, ["transform", mat(Matrix44.z_rotate(0.7) @ Matrix44.translate(0.1, 0.2, 0.3))])

# --- segment checks (0, negative, too large)
for bad in [0, -1, -100, 1_000_001, 2_000_000]:
    S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["approximate", bad])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], [2, -1, 0.5]], ["flattening", 0.1, bad])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", -0.1, 4])
S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", 0.0, 4])

# --- nan/inf in every kind of vertex
BAD = ["nan", "inf", "-inf"]
for bad in BAD:
    bv = [bad, 0.0, 0.0]
    S(bv)  # start
    S([0, 0, 0], ["line_to", bv])
    S([0, 0, 0], ["move_to", bv])
    S([0, 0, 0], ["curve3_to", bv, [1, 1, 0]])
    S([0, 0, 0], ["curve3_to", [2, 0, 0], bv])
    S([0, 0, 0], ["curve4_to", bv, [1, 1, 0], [2, -1, 0]])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], bv, [2, -1, 0]])
    S([0, 0, 0], ["curve4_to", [3, 0, 0], [1, 1, 0], bv])
    S([0, 0, 0], ["start", bv])
    S([0, 0, 0], ["to_wcs", [0, 0, 1], bad])

# nan/inf in transform matrix entries
for bad in BAD:
    m = mat(Matrix44())
    m[5] = bad
    S([0, 0, 0], ["line_to", [1, 0, 0]], ["transform", m])

# nan/inf in flattening distance
for bad in BAD:
    S([0, 0, 0], ["curve3_to", [2, 0, 0], [1, 1, 0]], ["flattening", bad, 4])

# --- offset curve points (curve approximation points offset behavior)
# use curves where local-vs-absolute and end-point forcing can differ
S([10, 10, 10], ["curve3_to", [12, 10, 10], [11, 11, 10]], ["approximate", 4])
S([10, 10, 10], ["curve4_to", [13, 10, 10], [11, 11, 10], [12, 9, 10.5]], ["approximate", 7])
S([100, 100, 0], ["curve4_to", [103, 100, 0], [101, 101, 0], [102, 99, 0]], ["flattening", 0.01, 4])
S([0, 0, 0], ["line_to", [1, 0, 0]], ["curve4_to", [4, 0, 0], [2, 1, 0], [3, -1, 0]], ["curve3_to", [6, 0, 0], [5, 1, 0]], ["approximate", 9])
S([1e6, 1e6, 1e6], ["curve3_to", [1e6 + 2, 1e6, 1e6], [1e6 + 1, 1e6 + 1, 1e6]], ["approximate", 8])
S([1e-6, 1e-6, 0], ["curve4_to", [1e-6 + 3, 1e-6, 0], [1e-6 + 1, 1e-6 + 1, 0], [1e-6 + 2, 1e-6 - 1, 0]], ["flattening", 1e-9, 4])

rng = random.Random(0x5E3D)


def rvec(rng):
    return [rng.uniform(-50, 50), rng.uniform(-50, 50), rng.uniform(-5, 5)]


def rbad(rng):
    bad = rng.choice(BAD)
    v = rvec(rng)
    v[rng.randrange(3)] = bad
    return v


# deterministic random scripts covering all rules
for i in range(180):
    start = rvec(rng) if i % 7 else [0.0, 0.0, 0.0]
    ops = []
    # build a path with mixed commands
    ncmd = 1 + (i % 6)
    for j in range(ncmd):
        kind = (i + j) % 5
        if kind == 0:
            ops.append(["line_to", rvec(rng)])
        elif kind == 1:
            ops.append(["curve3_to", rvec(rng), rvec(rng)])
        elif kind == 2:
            ops.append(["curve4_to", rvec(rng), rvec(rng), rvec(rng)])
        elif kind == 3:
            ops.append(["move_to", rvec(rng)])
        else:
            ops.append(["line_to", rvec(rng)])
            ops.append(["close_sub_path"])
    # exercise transforms/reverse/subpaths/approx/flatten
    if i % 3 == 0:
        ops.append(["transform", mat(Matrix44.scale(rng.uniform(0.5, 2.0), rng.uniform(0.5, 2.0), 1.0))])
    if i % 4 == 0:
        ops.append(["reversed"])
    if i % 5 == 0:
        ops.append(["close"])
    ops.append(["approximate", 1 + (i % 12)])
    ops.append(["flattening", 0.05 + (i % 5) * 0.01, 2 + (i % 5)])
    ops.append(["sub_paths"])
    case("path", start, ops)

# random error cases: bad segments / bad distance
for i in range(60):
    start = rvec(rng)
    bad_seg = rng.choice([0, -1, -3, 1_000_001, 10_000_000])
    bad_dist = rng.choice([0.0, -0.1, -10.0, float('inf'), float('-inf'), float('nan')])
    if i % 2 == 0:
        case("path", start, [["curve3_to", rvec(rng), rvec(rng)], ["approximate", bad_seg]])
    else:
        # distance bad as token string when nan/inf
        d = enc_tok(bad_dist) if isinstance(bad_dist, float) and (math.isnan(bad_dist) or math.isinf(bad_dist)) else bad_dist
        case("path", start, [["curve4_to", rvec(rng), rvec(rng), rvec(rng)], ["flattening", d, 4]])

# random nan/inf vertex cases
for i in range(80):
    start = rvec(rng)
    bv = rbad(rng)
    kind = i % 8
    if kind == 0:
        case("path", bv, [["line_to", rvec(rng)]])
    elif kind == 1:
        case("path", start, [["line_to", bv]])
    elif kind == 2:
        case("path", start, [["move_to", bv]])
    elif kind == 3:
        case("path", start, [["curve3_to", bv, rvec(rng)]])
    elif kind == 4:
        case("path", start, [["curve3_to", rvec(rng), bv]])
    elif kind == 5:
        case("path", start, [["curve4_to", bv, rvec(rng), rvec(rng)]])
    elif kind == 6:
        case("path", start, [["curve4_to", rvec(rng), bv, rvec(rng)]])
    else:
        case("path", start, [["curve4_to", rvec(rng), rvec(rng), bv]])


def test_path_upstream_matches_python(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-path", "path_runner")

# ---- Part 1a: tools.py functions ----
# Reuse helpers from sibling parity modules (same encoding).

from ezdxf.math import Bezier3P, Bezier4P

T = _tools_mod
P = T.P
poly = T.poly
circle = T.circle
square = T.square
EMPTY_P = T.EMPTY
LINE_P = T.LINE
MP_P = T.MP
CURVE3_P = T.CURVE3
CURVE4_P = T.CURVE4
CURVE4_S_P = T.CURVE4_S
ALL_P = T.ALL

# to_multi_path / single_paths
for ps in [[], [EMPTY_P], [LINE_P], [LINE_P, EMPTY_P, MP_P], ALL_P, [MP_P, MP_P],
           [poly((0,0),(1,0),(1,1),close=True)], [circle(2,1), circle(1,1)]]:
    case("to_multi_path", ps)
    case("single_paths", ps)
# errors / nan-inf
for bad in [
    [{"start":["nan",0,0],"commands":[]}],
    [{"start":["inf",0,0],"commands":[]}],
    [{"start":["-inf",0,0],"commands":[]}],
    [{"start":[0,0,0],"commands":[[1,["nan",0,0]]]}],
    [{"start":[0,0,0],"commands":[[1,["inf",0,0]]]}],
]:
    case("to_multi_path", bad)
    case("single_paths", bad)

# transform_paths
for ps in [[], [EMPTY_P], [LINE_P], [MP_P], ALL_P]:
    case("transform_paths", ps, mat(Matrix44()))
    case("transform_paths", ps, mat(Matrix44.translate(1, 2, 3)))
    case("transform_paths", ps, mat(Matrix44.scale(2, 3, 4)))
    case("transform_paths", ps, mat(Matrix44.z_rotate(0.7)))
    case("transform_paths", ps, mat(Matrix44.chain(Matrix44.scale(1.5), Matrix44.translate(-1, 2, 0.5))))
# nan/inf in matrix and points
for bad in ["nan", "inf", "-inf"]:
    m = mat(Matrix44())
    m[5] = bad
    case("transform_paths", [LINE_P], m)
    case("transform_paths", [{"start":[bad,0,0],"commands":[]}], mat(Matrix44()))

# transform_paths_to_ocs
for ps in [[], [EMPTY_P], [LINE_P], [MP_P], ALL_P]:
    for ext in ([0,0,1],[0,0,-1],[1,1,1],[0.3,-0.4,0.5],[0,1,0],[1,0,0]):
        case("transform_paths_to_ocs", ps, ext)
case("transform_paths_to_ocs", [LINE_P], [0,0,0])
for bad in ["nan","inf","-inf"]:
    case("transform_paths_to_ocs", [LINE_P], [bad,0,1])
    case("transform_paths_to_ocs", [LINE_P], [0,bad,1])
    case("transform_paths_to_ocs", [{"start":[bad,0,0],"commands":[]}], [0,0,1])

# bbox
for ps in [[], [EMPTY_P], [LINE_P], [MP_P], [CURVE3_P], [CURVE4_P], [CURVE4_S_P], ALL_P,
           [circle(1,1)], [circle(3,4)], [square(2)], [square(2,1,1)]]:
    case("bbox", ps, True)
    case("bbox", ps, False)
# nan/inf
for bad in ["nan","inf","-inf"]:
    case("bbox", [{"start":[bad,0,0],"commands":[]}], True)
    case("bbox", [{"start":[bad,0,0],"commands":[]}], False)
    case("bbox", [{"start":[0,0,0],"commands":[[1,[bad,0,0]]]}], True)

# precise_bbox
for pth in [EMPTY_P, LINE_P, MP_P, CURVE3_P, CURVE4_P, CURVE4_S_P, square(2), circle(1,1), circle(2,2), circle(3,3)]:
    case("precise_bbox", pth)
for bad in ["nan","inf","-inf"]:
    case("precise_bbox", {"start":[bad,0,0],"commands":[]})
    case("precise_bbox", {"start":[0,0,0],"commands":[[1,[bad,0,0]]]})
    case("precise_bbox", {"start":[0,0,0],"commands":[[2,[1,0,0],[bad,1,0]]]})

# fit_paths_into_box
SIZES = [[1,1,1],[2,2,0],[0,4,4],[3,0,0],[0,0,0],[-1,1,1],[1,-1,0],[5,2,1e-7],[10,10,10]]
for ps in [[], [EMPTY_P], [LINE_P], [MP_P], [square(3,1,1)], [CURVE4_P, CURVE3_P], [P([0,0,0],[1,[0,0,0]])]]:
    for size in SIZES[:5]:
        case("fit_paths_into_box", ps, size, True, None)
        case("fit_paths_into_box", ps, size, False, None)
for size in SIZES[5:]:
    case("fit_paths_into_box", [LINE_P], size, True, None)
case("fit_paths_into_box", [LINE_P], [2,2,2], True, [[0,0,0],[10,10,10]])
case("fit_paths_into_box", [LINE_P], [2,2,2], False, [[0,0,0],[10,20,0]])
case("fit_paths_into_box", [LINE_P], [2,2,2], True, [[0,0,0],[0,0,0]])
case("fit_paths_into_box", [LINE_P], [2,2,2], True, [])
case("fit_paths_into_box", [LINE_P], [1,1,1], True, [[0,0,0],[1e-9,1e-9,1e-9]])
case("fit_paths_into_box", [LINE_P], [1,1,1], True, [[0,0,0],[1e-9,0,0]])
case("fit_paths_into_box", [LINE_P], [0,1,1], True, [[0,0,0],[5,0,0]])
case("fit_paths_into_box", [LINE_P], [1e300,1,1], True, [[0,0,0],[1e-300,0,0]])
case("fit_paths_into_box", [LINE_P], [1,1,1], True, [[0,0,0],[1e-13,1e-13,1e-13]])
case("fit_paths_into_box", [LINE_P], [1e-13,0,0], True, None)
for bad in ["nan","inf","-inf"]:
    case("fit_paths_into_box", [LINE_P], [bad,1,1], True, None)
    case("fit_paths_into_box", [LINE_P], [1,1,1], True, [[0,0,0],[bad,1,1]])

# add_bezier4p / add_bezier3p
C4 = [T.seg4([0,0,0],[1,2,0],[2,2,0],[3,0,0]), T.seg4([3,0,0],[4,-2,0],[5,-2,0],[6,0,0])]
C4_LIN = [T.seg4([0,0,0],[0,0,0],[3,0,0],[3,0,0])]
C4_HALF = [T.seg4([0,0,0],[0,0,0],[1,1,0],[3,0,0])]
C3 = [[[0,0,0],[1,2,0],[3,0,0]], [[3,0,0],[4,2,0],[6,0,0]]]
C3_LIN = [[[0,0,0],[0,0,0],[3,0,0]], [[3,0,0],[3,0,0],[6,0,0]], [[6,0,0],[7,1,0],[6,0,0]]]
for pth in [EMPTY_P, P([0,0,0]), P([6,0,0]), P([3,0,0]), P([-5,5,0]), LINE_P, CURVE4_P,
            P([0,0,0],[1,[6,0,1e-13]]), P([0,0,0],[1,[6,1e-6,0]])]:
    for cv in (C4, C4_LIN, C4_HALF, []):
        case("add_bezier4p", pth, cv)
    for cv in (C3, C3_LIN, []):
        case("add_bezier3p", pth, cv)
# nan/inf in control points
for bad in ["nan","inf","-inf"]:
    case("add_bezier4p", EMPTY_P, [[[bad,0,0],[1,1,0],[2,1,0],[3,0,0]]])
    case("add_bezier4p", EMPTY_P, [[[0,0,0],[bad,1,0],[2,1,0],[3,0,0]]])
    case("add_bezier4p", EMPTY_P, [[[0,0,0],[1,1,0],[bad,1,0],[3,0,0]]])
    case("add_bezier4p", EMPTY_P, [[[0,0,0],[1,1,0],[2,1,0],[bad,0,0]]])
    case("add_bezier3p", EMPTY_P, [[[bad,0,0],[1,1,0],[2,0,0]]])
    case("add_bezier3p", EMPTY_P, [[[0,0,0],[bad,1,0],[2,0,0]]])
    case("add_bezier3p", EMPTY_P, [[[0,0,0],[1,1,0],[bad,0,0]]])

# have_close_control_vertices
for a_, b_ in [(LINE_P, LINE_P), (LINE_P, EMPTY_P), (EMPTY_P, EMPTY_P), (CURVE4_P, CURVE4_S_P), (MP_P, MP_P), (MP_P, LINE_P), (CURVE3_P, CURVE3_P)]:
    for tol in [(1e-9,1e-12),(0.0,0.0),(1e-3,1e-3),(0.5,1.0),(-1.0,0.0),(0.0,-1.0)]:
        case("have_close_control_vertices", a_, b_, tol[0], tol[1])
case("have_close_control_vertices", LINE_P, P([0,0,0],[1,[4,5,6+1e-13]]), 1e-9, 1e-12)
case("have_close_control_vertices", LINE_P, P([0,0,0],[1,[4,5,6+1e-6]]), 1e-9, 1e-12)
for bad in ["nan","inf","-inf"]:
    case("have_close_control_vertices", {"start":[bad,0,0],"commands":[]}, LINE_P, 1e-9, 1e-12)
    case("have_close_control_vertices", LINE_P, {"start":[bad,0,0],"commands":[]}, 1e-9, 1e-12)
    case("have_close_control_vertices", LINE_P, LINE_P, bad, 0.0)
    case("have_close_control_vertices", LINE_P, LINE_P, 0.0, bad)

# lines_to_curve3 / lines_to_curve4
for pth in ALL_P + [P([0,0,0],[1,[0,0,0]]), P([0,0,0],[1,[0,0,0]],[1,[1,1,0]]), P([0,0,0],[1,[1e-13,0,0]]),
                  P([0,0,0],[1,[1,0,0]],[4,[3,3,0]],[1,[3,4,0]],[1,[3,4,0]]),
                  P([0,0,0],[1,[1,0,0]],[1,[2,0,0]],[1,[3,0,0]]),
                  P([0,0,0],[1,[1,1,0]],[1,[2,0,0]],[1,[3,1,0]],[1,[4,0,0]])]:
    case("lines_to_curve3", pth)
    case("lines_to_curve4", pth)
for bad in ["nan","inf","-inf"]:
    case("lines_to_curve3", {"start":[bad,0,0],"commands":[[1,[1,0,0]]]})
    case("lines_to_curve3", {"start":[0,0,0],"commands":[[1,[bad,0,0]]]})
    case("lines_to_curve4", {"start":[bad,0,0],"commands":[[1,[1,0,0]]]})
    case("lines_to_curve4", {"start":[0,0,0],"commands":[[1,[bad,0,0]]]})

# fillet / polygonal_fillet / chamfer / chamfer2
CORNER = [[0,0,0],[10,0,0],[10,10,0]]
ZIGZAG = [[0,0,0],[10,0,0],[10,10,0],[20,10,3],[20,0,0]]
for pts in [CORNER, ZIGZAG, [[0,0,0],[5,0,0],[10,0,0]], [[0,0,0],[5,0,0],[0,0,0]],
            [[0,0,0],[0,0,0],[10,0,0]], [[0,0,0],[10,0,0],[10,0,0]],
            [[0,0,0],[10,0,0]], [[0,0,0]], [], [[0,0,0],[1,0,0],[1,1e-9,0]],
            [[0,0,0],[1,1,1],[2,0,3],[3,3,1]]]:
    for r in (1.0,0.25,3.0,0.0,-1.0):
        case("fillet", pts, r)
        case("polygonal_fillet", pts, r, 32)
    for count in (-1,0,3,4,7,64):
        case("polygonal_fillet", pts, 1.0, count)
    for ln in (1.0,0.0,-2.0,30.0):
        case("chamfer", pts, ln)
    case("chamfer2", pts, 1.0, 2.0)
    case("chamfer2", pts, 0.0, -1.0)
    case("chamfer2", pts, -1.0, 0.0)
# nan/inf radii/lengths/points
for bad in ["nan","inf","-inf"]:
    case("fillet", CORNER, bad)
    case("polygonal_fillet", CORNER, bad, 8)
    case("polygonal_fillet", CORNER, 1.0, bad)
    case("chamfer", CORNER, bad)
    case("chamfer2", CORNER, bad, 1.0)
    case("chamfer2", CORNER, 1.0, bad)
    case("fillet", [[bad,0,0],[1,0,0],[1,1,0]], 1.0)
    case("chamfer", [[0,0,0],[bad,0,0],[1,1,0]], 1.0)

# triangulate
case("triangulate", [circle(3,8), circle(1,8)], 0.01, 16)
case("triangulate", [circle(3,8), circle(1,8)], 0.01, 4)
case("triangulate", [square(10), square(2,1,1)], 0.01, 16)
case("triangulate", [square(10), square(8,1,1), square(2,3,3), square(2,20,20)], 0.01, 4)
case("triangulate", [LINE_P, EMPTY_P], 0.01, 4)
case("triangulate", [], 0.01, 4)
case("triangulate", [MP_P], 0.01, 4)
case("triangulate", [CURVE4_P], 0.0, 4)
case("triangulate", [square(1)], 0.0, 4)
case("triangulate", [circle(1,1)], 0.0, 4)
case("triangulate", [circle(1,1)], 0.1, 1)
case("triangulate", [circle(1,1)], 0.1, 0)
case("triangulate", [square(10), square(2,1,1)], -0.01, 16)
case("triangulate", [square(10)], 0.01, -1)
case("triangulate", [square(10), square(2,1,1)], "nan", 16)
case("triangulate", [square(10), square(2,1,1)], "inf", 16)
case("triangulate", [square(10), square(2,1,1)], 0.01, "nan")
for bad in ["nan","inf","-inf"]:
    case("triangulate", [{"start":[bad,0,0],"commands":[]}], 0.01, 4)

# is_rectangular
RECT = [[0,0,0],[4,0,0],[4,2,0],[0,2,0]]
def rot(pts, a):
    c, s = math.cos(a), math.sin(a)
    return [[x*c-y*s, x*s+y*c, z] for x,y,z in pts]
def pl(pts, close=False):
    return poly(*pts, close=close)
for aligned in (True, False):
    for pts in [RECT, rot(RECT,0.5), [[0,0,0],[4,0,0],[4,2,0],[0.1,2,0]], RECT[:3], RECT+[[1,1,0]],
                [[0,0,0],[2,2,0],[0,4,0],[-2,2,0]], [[0,0,0],[4,0,0],[4,2,1e-13],[0,2,0]]]:
        case("is_rectangular", pl(pts), aligned)
        case("is_rectangular", pl(pts, True), aligned)
    for pth in (EMPTY_P, LINE_P, CURVE4_P, MP_P, square(3), square(1e-13)):
        case("is_rectangular", pth, aligned)
for bad in ["nan","inf","-inf"]:
    case("is_rectangular", {"start":[bad,0,0],"commands":[[1,[1,0,0]],[1,[1,1,0]],[1,[0,1,0]],[1,[bad,0,0]]]}, True)

# add_spline (tools list; shapes runner/expected supports it)
S = _shapes_mod
SPL_FIT = S.FIT_D
SPL_EMPTY = S.EMPTY
SPL_RAT = S.RAT
for base in (SPL_EMPTY, {"start":[8,0,0],"commands":[]}, {"start":[0,0,0],"commands":[[1,[1,1,0]]]},
             {"start":[0,0,0],"commands":[[1,[1,0,0]],[1,[2,0,0]]]}):
    for reset in (True, False):
        case("add_spline", base, SPL_FIT, 4, reset)
        case("add_spline", base, SPL_FIT, 1, reset)
        case("add_spline", base, SPL_FIT, 2, reset)
for sp in (SPL_RAT, S.spl([[0,0,0],[1,2,0],[3,2,0],[4,0,0]],3),
           S.spl([[0,0,0],[1,2,0],[3,2,0],[4,0,0],[5,1,1]],2),
           S.spl([[0,0,0],[1,2,0],[3,2,0],[4,0,0]],4,[0,1,2,3,4,5,6,7])):
    case("add_spline", SPL_EMPTY, sp, 4, True)
    case("add_spline", {"start":[0,0,0],"commands":[[1,[1,0,0]]]}, sp, 2, False)
# nan/inf in control points
for bad in ["nan","inf","-inf"]:
    case("add_spline", SPL_EMPTY, S.spl([[bad,0,0],[1,2,0],[3,2,0],[4,0,0]],4), 4, True)
    case("add_spline", SPL_EMPTY, S.spl([[0,0,0],[bad,2,0],[3,2,0],[4,0,0]],4), 4, True)
# bad level
case("add_spline", SPL_EMPTY, SPL_FIT, 0, True)
case("add_spline", SPL_EMPTY, SPL_FIT, -1, True)

# add_ellipse
def E(center=(0,0,0), major_axis=(1,0,0), ratio=1.0, start_param=0.0, end_param=math.tau, extrusion=(0,0,1)):
    return {"center":list(center),"major_axis":list(major_axis),"ratio":ratio,
            "start_param":start_param,"end_param":end_param,"extrusion":list(extrusion)}

for seg in (1,2,4):
    case("add_ellipse", P([0,0,0]), E(), seg, True)
    case("add_ellipse", P([0,0,0]), E(center=(1,2,0), major_axis=(3,0,0), ratio=0.5), seg, True)
    case("add_ellipse", P([0,0,0]), E(start_param=0.0, end_param=math.pi), seg, True)
    case("add_ellipse", P([0,0,0]), E(start_param=math.pi/2, end_param=math.pi), seg, True)
    case("add_ellipse", P([5,0,0]), E(), seg, False)
    case("add_ellipse", P([5,0,0]), E(), seg, True)
case("add_ellipse", P([0,0,0]), E(ratio=0.0), 1, True)
case("add_ellipse", P([0,0,0]), E(ratio=1e-9), 1, True)
case("add_ellipse", P([0,0,0]), E(start_param=1.0, end_param=1.0), 1, True)
case("add_ellipse", P([0,0,0]), E(start_param=1.0, end_param=1.0+1e-10), 1, True)
case("add_ellipse", P([0,0,0]), E(center=(0,0,0), major_axis=(0,2,0), ratio=0.5, start_param=0, end_param=math.tau), 2, True)
case("add_ellipse", P([0,0,0]), E(extrusion=(0,0,-1)), 1, True)
# nan/inf
for bad in ["nan","inf","-inf"]:
    case("add_ellipse", P([0,0,0]), E(center=(bad,0,0)), 1, True)
    case("add_ellipse", P([0,0,0]), E(major_axis=(bad,0,0)), 1, True)
    case("add_ellipse", P([0,0,0]), E(ratio=bad), 1, True)
    case("add_ellipse", P([0,0,0]), E(start_param=bad), 1, True)

# add_2d_polyline
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0],[1,1,0]], False, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], True, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[2,0,0.5],[2,2,0]], False, [0,0,1], 0.0, 4)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[2,0,-0.5],[2,2,0]], False, [0,0,1], 0.0, 4)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,1.0],[1,1,0]], True, [0,0,1], 0.0, 2)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0]], False, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0]], False, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [], False, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0],[1,1,0]], False, [0,0,1], 2.5, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0],[1,1,0]], True, [0,0,-1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,1e-7],[1,0,0],[1,1,0]], False, [0,0,1], 0.0, 1)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0],[1,1,0.2],[2,1,0]], False, [0,0,1], 0.0, 2)
# bad: non-empty path
case("add_2d_polyline", P([0,0,0],[1,[1,0,0]]), [[0,0,0],[1,0,0]], False, [0,0,1], 0.0, 1)
# nan/inf
for bad in ["nan","inf","-inf"]:
    case("add_2d_polyline", P([0,0,0]), [[bad,0,0],[1,0,0]], False, [0,0,1], 0.0, 1)
    case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,bad,0]], False, [0,0,1], 0.0, 1)
    case("add_2d_polyline", P([0,0,0]), [[0,0,bad],[1,0,0]], False, [0,0,1], 0.0, 1)
    case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0]], False, [bad,0,1], 0.0, 1)
    case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0]], False, [0,0,1], bad, 1)
# zero/negative segments
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0.5],[1,1,0]], False, [0,0,1], 0.0, 0)
case("add_2d_polyline", P([0,0,0]), [[0,0,0],[1,0,0.5],[1,1,0]], False, [0,0,1], 0.0, -1)

# top-up 1a to >=25 per function
for ps in [
    [P([0,0,0],[1,[1,0,0]],[1,[1,1,0]],[1,[0,1,0]],[1,[0,0,0]])],
    [P([0,0,0],[2,[2,0,0],[1,1,0]])],
    [P([0,0,0],[3,[3,0,0],[1,1,0],[2,-1,0]])],
    [circle(1,2)],
    [square(1), P([0,0,0],[1,[0.5,0.5,0]])],
    [P([0,0,0],[4,[5,5,0]],[1,[6,5,0]])],
    [P([1,2,3])],
    [P([0,0,0],[1,[1,0,0]],[4,[2,2,0]],[1,[3,2,0]])],
    [P([0,0,0],[1,[1,0,0]],[1,[1,1,0]]), P([2,2,0],[1,[3,2,0]])],
]:
    case("to_multi_path", ps)
    case("single_paths", ps)
    case("transform_paths", ps, mat(Matrix44()))
    case("transform_paths", ps, mat(Matrix44.scale(1,-1,1)))
    case("transform_paths_to_ocs", ps, [0,0,1])
    case("transform_paths_to_ocs", ps, [0,0,-1])
    case("bbox", ps, True)
    case("bbox", ps, False)
    case("precise_bbox", ps[0] if ps else P([0,0,0]))
    case("fit_paths_into_box", ps, [5,5,0], True, None)
    case("fit_paths_into_box", ps, [5,5,0], False, None)

# more lines_to_curve / add_bezier / is_rectangular / bbox
for pth in [P([0,0,0]), P([0,0,0],[1,[1,0,0]]), P([0,0,0],[1,[1,0,0]],[1,[2,1,0]]),
            P([0,0,0],[1,[1,0,0]],[1,[2,0,0]],[1,[3,0,0]],[1,[4,0,0]]),
            P([0,0,0],[2,[2,0,0],[1,1,0]],[1,[3,0,0]]),
            P([0,0,0],[3,[3,0,0],[1,1,0],[2,-1,0]],[1,[4,0,0]]),
            P([1,1,0],[1,[2,1,0]],[4,[5,5,0]],[1,[6,5,0]]),
            circle(1,2), square(1)]:
    case("lines_to_curve3", pth)
    case("lines_to_curve4", pth)
    case("add_bezier4p", pth, [])
    case("add_bezier3p", pth, [])
    case("is_rectangular", pth, True)
    case("is_rectangular", pth, False)

# more triangulate/fillet/chamfer/polygonal_fillet
for r in (0.5, 2.0, -0.5, 0.0, 100.0):
    case("fillet", [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], r)
    case("chamfer", [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], r)
    case("chamfer2", [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], r, 0.5)
    case("polygonal_fillet", [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], r, 8)
for n in (2,8,16):
    case("polygonal_fillet", [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], 0.2, n)
case("triangulate", [square(2)], 0.01, 4)
case("triangulate", [circle(2,2)], 0.01, 8)
case("triangulate", [square(5), square(1,1,1)], 0.1, 8)
case("triangulate", [P([0,0,0],[1,[1,0,0]],[1,[0,1,0]],[1,[0,0,0]])], 0.01, 4)
case("triangulate", [square(3)], -1.0, 4)

# ---- Part 1b: shapes.py functions ----
S = _shapes_mod

# from_vertices
for verts in [[], [[1,2]], [[0,0],[1,0]], [[0,0],[1,0],[1,1],[0,1]],
              [[0,0],[0,0],[1,0],[1,0,0],[1,1e-13]], [[0,0,0],[0,0,1e-13]],
              [[1,2,3],[4,5,6],[1,2,3]], [[0,0],[1,0],[2,0]], [[0,0],[1,1],[2,0],[1,-1]],
              [[0,0,0],[1,0,0],[1,1,0],[0,1,0]], [[5,5],[5,5]], [[0,0],[1e-14,0]]]:
    for close in (False, True):
        case("from_vertices", verts, close)
for bad in ["nan","inf","-inf"]:
    case("from_vertices", [[bad,0,0],[1,0,0]], False)
    case("from_vertices", [[0,0,0],[bad,0,0]], True)

# unit_circle / wedge
SPANS = [(0, math.tau),(0, math.pi/2),(1.0,2.5),(-1,1),(0,1e-3),(0,8*math.pi),(2,2),(3,1),(-math.pi,math.pi),(0,-math.pi/2)]
for s,e in SPANS:
    for seg in (1,2,4,8):
        case("unit_circle", s, e, seg, None)
        case("wedge", s, e, seg, None)
    case("unit_circle", s, e, 1, S.M(Matrix44.scale(2)))
    case("wedge", s, e, 1, S.M(Matrix44.scale(2)))
case("unit_circle", 0, math.tau, 0, None)
case("unit_circle", 0, math.tau, -2, None)
case("wedge", 0, math.tau, 0, None)
case("wedge", 0, math.tau, -1, None)
for bad in ["nan","inf","-inf"]:
    case("unit_circle", bad, 1.0, 1, None)
    case("unit_circle", 0.0, bad, 1, None)
    case("unit_circle", 0.0, 1.0, 1, S.M(Matrix44())) # not bad
    case("wedge", bad, 1.0, 1, None)
    case("wedge", 0.0, bad, 1, None)

# elliptic_transformation
for args in [([0,0,0],1,1,0), ([1,2,3],2,0.5,math.pi/2), ([-1,0,0],1,1,0),
             ([0,0,1e-13],3,0.25,0.3), ([0,0],1e-6,1,0), ([0,0],1e-7,1,0),
             ([0,0],1,1e-7,0), ([0,0],1,1e-6,0), ([0,0],-1,1,0), ([0,0],1,-1,0),
             ([0,0,0],5,1,math.pi), ([2,2,2],0.1,0.1,0.1), ([0,0,0],100,0.01,0.0),
             ([0,0,0],1,0.999,1.23), ([3,4,5],2,0.3,-1.0)]:
    case("elliptic_transformation", *args)
for bad in ["nan","inf","-inf"]:
    case("elliptic_transformation", [bad,0,0], 1, 1, 0)
    case("elliptic_transformation", [0,0,0], bad, 1, 0)
    case("elliptic_transformation", [0,0,0], 1, bad, 0)
    case("elliptic_transformation", [0,0,0], 1, 1, bad)

# rect
for w,h in [(1,1),(3,2),(0,0),(1,0),(0,1),(-1,1),(1,-1),(1e-9,1),(1e-10,1),(1,1e-10),(0.1,7.3),(100,200),(-5,-3)]:
    case("rect", w, h, None)
    case("rect", w, h, S.M(Matrix44.z_rotate(math.pi/4)))
for bad in ["nan","inf","-inf"]:
    case("rect", bad, 1, None)
    case("rect", 1, bad, None)

# ngon
for args in [(3,None,1.0),(4,2.0,1.0),(5,None,2.5),(6,1.0,9.0),(2,None,1.0),(0,None,1.0),
             (3,0.0,1.0),(3,-1.0,1.0),(3,None,0.0),(3,None,-1.0),(12,None,1e-9),(8,None,5.0),(3,1.0,1.0)]:
    case("ngon", *args, None)
    case("ngon", *args, S.M(Matrix44.scale(2)))
for bad in ["nan","inf","-inf"]:
    case("ngon", 5, None, bad, None)
    case("ngon", 5, bad, 1.0, None)

# star
for args in [(3,1,0.5),(5,2,1),(8,1,3),(2,1,1),(3,0,1),(3,1,0),(3,-1,1),(4,2,1),(6,3,1.5),(10,5,2)]:
    case("star", *args, None)
    case("star", *args, S.M(Matrix44.z_rotate(0.3)))
for bad in ["nan","inf","-inf"]:
    case("star", 5, bad, 1, None)
    case("star", 5, 1, bad, None)

# gear
for args in [(8,0.2,0.4,0.3,2.0),(3,0.5,1.0,0.5,2.0),(2,1,1,1,5),(8,0,1,1,5),(8,1,1,0,5),
             (8,1,1,5,5),(8,1,1,6,5),(8,5,1,1,2),(20,0.1,0.2,0.3,3.0),(6,0.2,0.2,0.5,1.0)]:
    case("gear", *args, None)
    case("gear", *args, S.M(Matrix44.scale(1.5)))
for bad in ["nan","inf","-inf"]:
    case("gear", 8, bad, 0.2, 0.3, 2.0, None)
    case("gear", 8, 0.2, bad, 0.3, 2.0, None)
    case("gear", 8, 0.2, 0.2, bad, 2.0, None)
    case("gear", 8, 0.2, 0.2, 0.3, bad, None)

# helix
for r,p,t,ccw,seg in [(2.0,1.0,10,True,4),(2.0,1.0,10,False,4),(2.0,-1.0,3,True,4),
                      (1,0.5,0.0,True,4),(1,0.5,0.3,True,4),(1,0.5,2.25,False,3),
                      (1,0.5,1,True,0),(1,0.5,0,True,0),(1,0.5,2,True,-1),
                      (1,0.5,1e-7,True,4),(1,0.5,-1.5,True,4),(1,0.0,2.5,True,4),
                      (1,1,1,True,1),(1,1,1,True,2),(0.1,0.1,5,True,8),(5,2,1.5,False,6)]:
    case("helix", r,p,t,ccw,seg)
for bad in ["nan","inf","-inf"]:
    case("helix", bad, 1.0, 2.0, True, 4)
    case("helix", 1.0, bad, 2.0, True, 4)
    case("helix", 1.0, 1.0, bad, True, 4)

# ---- Part 1c: converter.py functions ----
# to_* converter functions (reuse conv_mod builders/encoding)

def _add_conv(fn, names, **opts):
    paths = _conv_mod.build_paths({"names": names, "opts": opts})
    args = [[enc(p) for p in paths], opts]
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": args, "names": names, "opts": opts})

for names in (["path"], ["path1"], ["multi"], ["curve3"], ["empty"], [], ["path","multi"], ["nested"], ["g1"]):
    for fn in ("to_lwpolylines","to_polylines2d","to_polylines3d","to_lines","to_splines_and_polylines"):
        _add_conv(fn, names)
for fn in ("to_lwpolylines","to_polylines2d","to_hatches","to_mpolygons"):
    _add_conv(fn, ["path1@rot"], extrusion=list(_conv_mod.mk_rot_extrusion()[1]))
    _add_conv(fn, ["path"], distance=0.5, segments=2)
    _add_conv(fn, ["empty"], extrusion=[0,1,0])
    _add_conv(fn, ["path"], extrusion=[0,0,0])
for edge in (True, False):
    for n in ("path","path1","multi","curve3","g1","nested","empty"):
        _add_conv("to_hatches", [n], edge_path=edge)
    _add_conv("to_hatches", ["nested"], edge_path=edge, extrusion=[0,0,-1])
    _add_conv("to_hatches", ["nested","path"], edge_path=edge)
for n in ("path","nested","curve3"):
    _add_conv("to_mpolygons", [n], dxfattribs={"color":6,"fill_color":1})
    _add_conv("to_mpolygons", [n])
for n in ("path","curve3","g1","multi","empty","nested"):
    _add_conv("to_bsplines_and_vertices", [n])
    _add_conv("to_bsplines_and_vertices", [n], g1_tol=1.0)
    _add_conv("to_splines_and_polylines", [n], g1_tol=1.0)
# more to_lines / to_polylines3d variants
for n in ("path","path1","curve3","g1","nested"):
    _add_conv("to_lines", [n], distance=0.1)
    _add_conv("to_polylines3d", [n], distance=0.1)
    _add_conv("to_polylines2d", [n], distance=0.1, segments=2)
    _add_conv("to_lwpolylines", [n], distance=0.1, segments=2)
# bad/edge inputs
_add_conv("to_hatches", ["path"], extrusion=["nan",0,1])
_add_conv("to_hatches", ["path"], extrusion=["inf",0,1])
_add_conv("to_lwpolylines", ["path"], extrusion=[0,0,"nan"])


# make_path cases (one call per case)
def _add_make(kind, dxf=None, **kw):
    spec = {"kind": kind, "dxf": dxf or {}, **kw}
    CASES.append({"id": f"make_path:{len(CASES)}", "fn": "make_path", "args": [spec]})

_add_make("line", {"start": (0,0,0), "end": (1,2,3)})
_add_make("line", {"start": (0,0,0), "end": (0,0,0)})
_add_make("line", {"start": (-5,-5,-5), "end": (5,5,5)})
_add_make("line", {"start": (1,1,1), "end": (1,1,1)})
_add_make("arc", {"center": (0,0,0), "radius": 5, "start_angle": 0, "end_angle": 180})
_add_make("arc", {"center": (1,2,0), "radius": 3, "start_angle": 45, "end_angle": 90})
_add_make("arc", {"center": (0,0,0), "radius": 0, "start_angle": 0, "end_angle": 180})
_add_make("arc", {"center": (0,0,0), "radius": 1, "start_angle": 360, "end_angle": 0})
_add_make("arc", {"center": (0,0,0), "radius": 2, "start_angle": -30, "end_angle": 30})
_add_make("circle", {"center": (0,0,0), "radius": 5})
_add_make("circle", {"center": (1,2,3), "radius": 0.1})
_add_make("circle", {"center": (0,0,0), "radius": 0})
_add_make("circle", {"center": (-1,-1,0), "radius": 10})
_add_make("ellipse", {"center": (0,0,0), "major_axis": (5,0,0), "ratio": 0.5, "start_param": 0, "end_param": math.tau})
_add_make("ellipse", {"center": (0,0,0), "major_axis": (3,1,0), "ratio": 0.25, "start_param": 0, "end_param": math.pi})
_add_make("ellipse", {"center": (0,0,0), "major_axis": (1,0,0), "ratio": 1.0, "start_param": 0, "end_param": math.tau})
_add_make("lwpolyline", points=[(0,0,0,0,0),(1,0,0,0,0),(1,1,0,0,0)], closed=False)
_add_make("lwpolyline", points=[(0,0,0,0,0),(2,0,0.5,0,0),(2,2,0,0,0)], closed=True)
_add_make("lwpolyline", points=[(0,0,0,0,0)], closed=False)
_add_make("lwpolyline", points=[], closed=False)
_add_make("polyline2d", points=[(0,0,0),(1,0,0),(1,1,0)], closed=False)
_add_make("polyline2d", points=[(0,0,0),(2,0,0.5),(2,2,0)], closed=True)
_add_make("polyline2d", points=[(0,0,0)], closed=False)
_add_make("polyline3d", points=[(0,0,0),(1,0,0),(2,1,1)], closed=False, flags=8)
_add_make("polyline3d", points=[(0,0,0),(1,0,0),(1,1,0),(0,1,0)], closed=True, flags=8)
_add_make("spline", dxf={"degree":3}, control_points=[(0,0,0),(1,1,0),(2,-1,0),(3,0,0)], knots=[0,0,0,0,1,1,1,1])
_add_make("solid", vtx=[(0,0,0),(1,0,0),(1,1,0),(0,1,0)])
_add_make("trace", vtx=[(0,0,0),(2,0,0),(2,1,0),(0,1,0)])
_add_make("3dface", vtx=[(0,0,0),(1,0,0),(1,1,0),(0,1,0)])

# top-up converter counts
for n in ("path","path1","multi","curve3","g1","nested","empty"):
    _add_conv("to_mpolygons", [n])
    _add_conv("to_mpolygons", [n], distance=0.2)
    _add_conv("to_bsplines_and_vertices", [n], g1_tol=0.01)
    _add_conv("to_splines_and_polylines", [n])
for n in ("path","path1","multi","curve3","g1","nested","empty"):
    _add_conv("to_lines", [n])
    _add_conv("to_lines", [n], distance=0.05)
    _add_conv("to_polylines3d", [n])
    _add_conv("to_polylines3d", [n], distance=0.05)
    _add_conv("to_polylines2d", [n])
    _add_conv("to_polylines2d", [n], distance=0.05)
    _add_conv("to_lwpolylines", [n])
    _add_conv("to_lwpolylines", [n], distance=0.05)
    _add_conv("to_hatches", [n])
for ps in [[P([0,0,0],[1,[1,0,0]],[1,[1,1,0]],[1,[0,1,0]],[1,[0,0,0]])],
           [P([0,0,0],[2,[2,0,0],[1,1,0]])],
           [P([0,0,0],[3,[3,0,0],[1,1,0],[2,-1,0]])],
           [P([1,2,3])]]:
    case("to_multi_path", ps)
    case("single_paths", ps)
