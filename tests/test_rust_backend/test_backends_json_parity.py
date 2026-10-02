# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons.drawing.json against Rust (mirrors test_826/test_827).

CustomJSONBackend and GeoJSONBackend cross as op-scripts (first error aborts):
configure, clear, point, line, solid_lines, path, filled_paths, polygon, data,
string(indent). Inputs are built identically on both sides: a path is
{"start": [x, y], "ops": [["L"|"M"|"Q"|"C", [x, y], ...]]} replayed on
`ezdxf.path.Path` and converted with `BkPath2d(path)`. Also `orient_paths`,
`geojson_ring`, `geojson_polygons` directly. Dict key order is part of the
result (the string form is compared byte for byte). Tuples compare as lists.
draw_image/set_background/finalize/enter_entity/exit_entity (no-ops) are covered in
test_backends_more_parity.py. Not covered: NaN/inf coordinates (cannot cross JSON),
a custom Python `properties_maker`/`transform_func` (only the two used by the
upstream tests plus the world-mercator factory cross the bridge).
Python is the oracle, exceptions by type name.
"""

from __future__ import annotations

import json as _json

from ezdxf import path as ezpath
from ezdxf.addons.drawing import json
from ezdxf.addons.drawing.backend import BackendProperties, BkPath2d, BkPoints2d
from ezdxf.addons.drawing.config import Configuration
from ezdxf.math import Vec2
from ezdxf.npshapes import orient_paths

from ._bridge import assert_parity

CASES: list[dict] = []


def case(fn: str, *args) -> None:
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


RED = ["#ff0000", 0.25, "One"]
THIN = ["#00ff00ff", 0.01, "Layer \u00e4\u00f6 \"q\" \\ \u20ac"]
HEAVY = ["#0000ff", 1.7349, "heavy"]


def rect(x0, y0, x1, y1, cw=False):
    pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
    if cw:
        pts = pts[::-1]
    return {"start": pts[0], "ops": [["L", p] for p in pts[1:]]}


def multi(*parts):
    ops = []
    start = parts[0]["start"]
    for i, p in enumerate(parts):
        if i:
            ops.append(["M", p["start"]])
        ops.extend(p["ops"])
    return {"start": start, "ops": ops}


CURVY = {
    "start": [2, 2],
    "ops": [["L", [4, 2]], ["Q", [6, 3], [8, 2]], ["C", [9, 3], [10, 3], [11, 2]]],
}
CURVY_CLOSED = {
    "start": [0, 0],
    "ops": [["C", [4, -2], [8, -2], [10, 0]], ["Q", [5, 6], [0, 0]]],
}
OPEN_TRI = {"start": [0, 0], "ops": [["L", [4, 0]], ["L", [4, 3]]]}
EMPTY = {"start": [1, 1], "ops": []}
MOVE_FIRST = {"start": [0, 0], "ops": [["M", [5, 5]], ["L", [6, 5]], ["L", [6, 6]]]}
TRAILING_MOVE = {"start": [0, 0], "ops": [["L", [1, 0]], ["L", [1, 1]], ["M", [4, 4]]]}
DOUBLE_MOVE = {"start": [0, 0], "ops": [["L", [1, 0]], ["M", [4, 4]], ["M", [5, 5]], ["L", [6, 5]]]}
TWO = [rect(0, 0, 10, 10), rect(20, 0, 30, 10, cw=True)]
NESTED = [
    rect(0, 0, 100, 100),
    rect(10, 10, 90, 90, cw=True),
    rect(20, 20, 80, 80),
    rect(30, 30, 40, 40, cw=True),
    rect(50, 30, 60, 40, cw=True),
    rect(200, 0, 300, 100),
    rect(210, 10, 290, 90),
]
HOLES = [rect(0, 0, 100, 100), rect(10, 10, 30, 30, cw=True), rect(50, 50, 70, 70), rect(5, 5, 6, 6)]
DEGENERATE = [{"start": [0, 0], "ops": [["L", [1, 1]]]}]
SINGLE_POINT_RECT = rect(0, 0, 0, 0)


def to_path(spec):
    p = ezpath.Path(tuple(spec["start"]))
    for op in spec["ops"]:
        k, pts = op[0], op[1:]
        if k == "L":
            p.line_to(tuple(pts[0]))
        elif k == "M":
            p.move_to(tuple(pts[0]))
        elif k == "Q":
            p.curve3_to(tuple(pts[1]), tuple(pts[0]))
        else:
            p.curve4_to(tuple(pts[2]), tuple(pts[0]), tuple(pts[1]))
    return BkPath2d(p)


def bp(v):
    return BackendProperties(color=v[0], lineweight=v[1], layer=v[2])


def v2(p):
    return Vec2(p[0], p[1])


def no_properties(color, stroke_width, layer):
    return {}


def make_backend(spec):
    if spec["kind"] == "custom":
        return json.CustomJSONBackend(orient_paths=spec["orient"])
    maker = no_properties if spec["maker"] == "empty" else json.properties_maker
    tol = spec["tf"]
    tf = json.no_transform if tol is None else json.make_world_mercator_to_gps_function(tol)
    return json.GeoJSONBackend(properties_maker=maker, transform_func=tf)


def py_script(spec, *ops):
    b = make_backend(spec)
    out = []
    for op in ops:
        name, a = op[0], op[1:]
        if name == "configure":
            minlw, scaling, flat = a[0]
            b.configure(Configuration(min_lineweight=minlw, lineweight_scaling=scaling, max_flattening_distance=flat))
        elif name == "clear":
            b.clear()
        elif name == "point":
            b.draw_point(v2(a[0]), bp(a[1]))
        elif name == "line":
            b.draw_line(v2(a[0]), v2(a[1]), bp(a[2]))
        elif name == "solid_lines":
            b.draw_solid_lines([(v2(s), v2(e)) for s, e in a[0]], bp(a[1]))
        elif name == "path":
            b.draw_path(to_path(a[0]), bp(a[1]))
        elif name == "filled_paths":
            b.draw_filled_paths([to_path(p) for p in a[0]], bp(a[1]))
        elif name == "polygon":
            b.draw_filled_polygon(BkPoints2d([v2(p) for p in a[0]]), bp(a[1]))
        elif name == "data":
            out.append(_json.loads(_json.dumps(b.get_json_data())))
        elif name == "string":
            out.append(b.get_string(indent=a[0]))
        else:
            raise AssertionError(name)
    return out


def custom(*ops, orient=False):
    case("json_script", {"kind": "custom", "orient": orient}, *ops)


def geo(*ops, maker="default", tf=None):
    case("json_script", {"kind": "geo", "maker": maker, "tf": tf}, *ops)


DATA = ["data"]
LINES3 = [[[0, 0], [1, 0]], [[2, 0], [3, 0]], [[4, 0], [5, 0]]]
TRI = [[0, 0], [2, 0], [1, 1]]
CFG_DEFAULT = (None, 1.0, 0.01)

# --- TestCustomJSONBackend (test_826) ---
custom(["point", [13, 17], RED], DATA)
custom(["solid_lines", LINES3, RED], DATA)
custom(["path", CURVY, RED], DATA)
custom(["polygon", TRI, RED], DATA)
custom(["point", [13, 17], RED], ["string", 4])
custom(["point", [13, 17], RED], ["string", 2], ["string", 0], ["string", "\t"], ["string", "--"])
custom(DATA, ["string", 2])

# --- more shapes, empties, closed polygons, line ---
custom(["line", [0, 0], [3.5, -2.25], RED], ["line", [1e-7, 1e22], [0.1, 1e16], RED], DATA, ["string", 2])
custom(["solid_lines", [], RED], ["path", EMPTY, RED], ["filled_paths", [], RED], ["polygon", [], RED], DATA)
custom(["polygon", [[0, 0], [1, 1]], RED], ["polygon", TRI + [[0, 0]], RED], ["polygon", TRI + [[1e-13, 1e-13]], RED], DATA)
custom(["path", MOVE_FIRST, RED], ["path", TRAILING_MOVE, RED], ["path", DOUBLE_MOVE, RED], DATA)
custom(["path", CURVY_CLOSED, THIN], ["point", [-0.0, 2], THIN], DATA, ["string", 2])
custom(["filled_paths", [rect(0, 0, 4, 4)], HEAVY], DATA, ["string", 1])
custom(["filled_paths", [CURVY_CLOSED, OPEN_TRI], RED], DATA)
custom(["filled_paths", [multi(*TWO)], RED], DATA)
custom(["filled_paths", [EMPTY], RED], ["filled_paths", [EMPTY, rect(0, 0, 1, 1)], RED], DATA)
custom(["filled_paths", [multi(MOVE_FIRST, rect(0, 0, 1, 1), DOUBLE_MOVE)], RED], DATA)
custom(["filled_paths", NESTED, RED], DATA)
custom(["filled_paths", [multi(*NESTED)], RED], DATA)
custom(["filled_paths", HOLES, RED], DATA)

# --- orient_paths on demand ---
custom(["filled_paths", NESTED, RED], DATA, orient=True)
custom(["filled_paths", [multi(*NESTED)], RED], DATA, orient=True)
custom(["filled_paths", HOLES, RED], DATA, orient=True)
custom(["filled_paths", TWO, RED], DATA, orient=True)
custom(["filled_paths", [rect(0, 0, 4, 4, cw=True)], RED], DATA, orient=True)  # < 2 paths: unchanged
custom(["filled_paths", [multi(*TWO)], RED], DATA, orient=True)
custom(["filled_paths", DEGENERATE + [rect(0, 0, 4, 4)], RED], DATA, orient=True)  # ValueError (2 vertices)
custom(["filled_paths", [CURVY_CLOSED, rect(-10, -10, 20, 20, cw=True)], RED], DATA, orient=True)
for pset in (NESTED, HOLES, TWO, [multi(*NESTED)], [rect(0, 0, 1, 1)], [], [EMPTY, rect(0, 0, 1, 1)], DEGENERATE + TWO):
    case("json_orient", pset)

# --- configure: min_lineweight / scaling / fixed lineweight ---
for cfg in (
    (None, 1.0, 0.01),
    (0, 1.0, 0.01),
    (1, 1.0, 0.01),
    (6, 1.0, 0.5),
    (6, 2.5, 0.5),
    (6, 0.0, 0.01),  # fixed lineweight from min_lineweight
    (None, 0.0, 0.01),  # scaling 0 without min_lineweight: fixed = default 0.05
    (30, 0.0, 0.2),
    (0.4, 4.0, 0.001),
    (300, 0.1, 1.0),
):
    for pr in (RED, THIN, HEAVY):
        custom(["configure", cfg], ["point", [1, 2], pr], ["path", CURVY, pr], DATA)
        geo(["configure", cfg], ["point", [1, 2], pr], DATA)
custom(["point", [0, 0], ["#000", 0.125, "a"]], ["point", [0, 0], ["#000", 0.135, "a"]], ["point", [0, 0], ["#000", 0.145, "a"]],
       ["point", [0, 0], ["#000", 0.285, "a"]], ["point", [0, 0], ["#000", 0.995, "a"]], ["point", [0, 0], ["#000", 12.345, "a"]], DATA)
custom(["configure", (None, 1.0, 0.01)], ["point", [1, 1], RED], ["clear"], DATA, ["point", [2, 2], RED], DATA)

# --- TestGeoJSONBackend (test_827) ---
geo(["point", [13, 17], RED], DATA)
geo(["point", [13, 17], RED], ["string", 4])
geo(["point", [13, 17], RED], ["line", [0, 0], [1, 1], THIN], DATA, ["string", 2])
geo(DATA)
geo(DATA, ["string", 2], maker="empty")
geo(["point", [13, 17], RED], DATA, maker="empty")
geo(["solid_lines", LINES3, RED], DATA, maker="empty")
geo(["path", CURVY, RED], DATA, maker="empty")
geo(["polygon", TRI, RED], DATA, maker="empty")
geo(["solid_lines", LINES3, RED], ["line", [0, 0], [1, 1], RED], DATA)
geo(["solid_lines", [], RED], ["path", EMPTY, RED], ["filled_paths", [], RED], ["polygon", [[0, 0]], RED], DATA)
geo(["path", CURVY, RED], ["path", CURVY_CLOSED, RED], ["path", OPEN_TRI, RED], ["path", MOVE_FIRST, RED], DATA)
geo(["configure", (None, 1.0, 5.0)], ["path", CURVY_CLOSED, RED], DATA, maker="empty")
geo(["configure", (None, 1.0, 0.0001)], ["path", CURVY_CLOSED, RED], DATA, maker="empty")
geo(["polygon", TRI + [[0, 0]], RED], ["polygon", TRI, THIN], DATA)
geo(["filled_paths", [rect(0, 0, 4, 4)], RED], DATA)
geo(["filled_paths", [rect(0, 0, 4, 4, cw=True)], RED], DATA)
geo(["filled_paths", [CURVY_CLOSED], RED], ["filled_paths", [OPEN_TRI], RED], DATA)
geo(["filled_paths", [EMPTY], RED], DATA)
geo(["filled_paths", [MOVE_FIRST], RED], DATA)
geo(["filled_paths", [multi(*TWO)], RED], DATA)
geo(["filled_paths", NESTED, RED], DATA)
geo(["filled_paths", [multi(*NESTED)], RED], DATA)
geo(["filled_paths", HOLES, RED], DATA)
geo(["filled_paths", [multi(*HOLES)], RED], DATA)
geo(["filled_paths", DEGENERATE, RED], DATA)  # ValueError
geo(["filled_paths", [rect(0, 0, 4, 4)], RED], ["filled_paths", DEGENERATE, RED], DATA)  # error aborts the script
geo(["path", {"start": [0, 0], "ops": [["L", [1, 1]]]}, RED], ["data"], ["string", 2])

# --- coordinate transform: world mercator -> gps ---
MERC = [[1113194.9, 6446275.8], [-2.0037508e7, 1.0e7], [0, 0], [1e6, -5e6], [123456.789, 4321.5]]
for tol in (1e-6, 1e-9, 1e-3):
    for m in MERC:
        geo(["point", m, RED], DATA, tf=tol)
    geo(["line", MERC[0], MERC[1], RED], ["solid_lines", [[MERC[2], MERC[3]], [MERC[3], MERC[4]]], RED],
        ["polygon", [MERC[0], MERC[3], MERC[4]], RED], DATA, tf=tol, maker="empty")
    geo(["path", {"start": MERC[0], "ops": [["L", MERC[3]], ["Q", MERC[2], MERC[4]]]}, RED], DATA, tf=tol)
    geo(["filled_paths", [rect(0, 0, 4e5, 4e5), rect(1e5, 1e5, 2e5, 2e5, cw=True)], RED], DATA, tf=tol)

# --- geojson_ring / geojson_polygons directly ---
for spec in (rect(0, 0, 4, 4), rect(0, 0, 4, 4, cw=True), OPEN_TRI, CURVY_CLOSED, CURVY, multi(*TWO), EMPTY, DEGENERATE[0], SINGLE_POINT_RECT):
    for hole in (False, True):
        for sag in (0.01, 1.0):
            case("json_ring", spec, hole, sag, None)
    case("json_ring", spec, False, 0.01, 1e-6)
for pset in (rect(0, 0, 4, 4), multi(*TWO), multi(*NESTED), multi(*HOLES), MOVE_FIRST, EMPTY, TRAILING_MOVE, DOUBLE_MOVE,
             multi(rect(0, 0, 4, 4), DEGENERATE[0]), multi(CURVY_CLOSED, rect(-10, -10, 20, 20, cw=True))):
    case("json_polygons", pset, 0.01, None)
    case("json_polygons", pset, 0.5, 1e-6)


def expected(c: dict):
    fn, a = c["fn"], c["args"]

    def run():
        if fn == "json_script":
            return py_script(*a)
        if fn == "json_ring":
            tol = a[3]
            tf = json.no_transform if tol is None else json.make_world_mercator_to_gps_function(tol)
            return _json.loads(_json.dumps(json.geojson_ring(to_path(a[0]), a[1], a[2], tf)))
        if fn == "json_polygons":
            tol = a[2]
            tf = json.no_transform if tol is None else json.make_world_mercator_to_gps_function(tol)
            return _json.loads(_json.dumps(json.geojson_polygons(to_path(a[0]), a[1], tf)))
        if fn == "json_orient":
            out = orient_paths([to_path(p) for p in a[0]])
            return [[[list(v) for v in p._vertices.tolist()], [int(x) for x in p._commands]] for p in out]
        raise AssertionError(fn)

    try:
        return run()
    except Exception as e:  # noqa: BLE001 - oracle exception name crosses the bridge
        return {"error": type(e).__name__}


def test_json_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, "dxf-backends", "backends_runner")
