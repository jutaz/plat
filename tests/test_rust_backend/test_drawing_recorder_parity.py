# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.addons.drawing.recorder (811b) + `_draw_viewports` (811c)
against Rust `dxf-drawing`.

Recorder/Player cross as op-scripts (first error aborts): background, point,
line, solid_lines, path, polygon, filled_paths, image, player(shared|copy),
snapshot/ident (object identity of records and filled paths before/after
cropping, the `is` asserts of 811b), crop, transform, bbox, records, replay
(plain or with an override function: new properties and/or a hidden layer).
Replayed output is collected by an identical recording backend on both sides.
Viewport selection crosses as the list of `dxf.status` values (None = unset).
`DXFGraphicProxy`/`Frontend` parts are in test_drawing_frontend_parity.py.
Python is the oracle.
"""

from __future__ import annotations

import pytest

pytest.importorskip("PIL")  # ezdxf.addons.drawing imports PIL

import numpy as np  # noqa: E402

from ezdxf import path as ezpath  # noqa: E402
from ezdxf.addons.drawing import recorder as R  # noqa: E402
from ezdxf.addons.drawing.backend import BackendInterface, ImageData  # noqa: E402
from ezdxf.addons.drawing.frontend import _draw_viewports  # noqa: E402
from ezdxf.addons.drawing.properties import BackendProperties  # noqa: E402
from ezdxf.entities import Viewport  # noqa: E402
from ezdxf.math import Matrix44, Vec2  # noqa: E402
from ezdxf.npshapes import NumpyPath2d, NumpyPoints2d  # noqa: E402

from ._bridge import assert_parity

PKG, BIN = "dxf-drawing", "drawing_runner"

CASES: list[dict] = []


def case(fn, *args):
    CASES.append({"id": f"{fn}:{len(CASES)}", "fn": fn, "args": list(args)})


P0 = ["#ff0000", 0.25, "L0", 1, "A1"]
P1 = ["#00ff00", 0.5, "L1", 2, "A2"]
P2 = ["#0000ff", 0.35, "L0", 3, "A3"]
OVR = ["#123456", 0.7, "X", 9, "FEFE"]


def rect_path(x0, y0, x1, y1):
    pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
    return {"start": pts[0], "ops": [["L", p] for p in pts[1:]]}


CURVY = {"start": [0, 0], "ops": [["Q", [50, 100], [100, 0]], ["C", [120, 20], [140, -20], [160, 0]]]}
MULTI = {"start": [0, 0], "ops": [["L", [10, 0]], ["L", [10, 10]], ["M", [200, 200]], ["L", [210, 200]],
                                  ["L", [210, 210]]]}
VERTS = {"from_vertices": [[0, 100], [50, 100], [100, 100]], "close": False}
CLOSED = {"from_vertices": [[10, 10], [20, 10], [20, 20], [10, 20]], "close": True}
HOLE_OUT = {"from_vertices": [[-10, -10], [-20, -10], [-20, -20], [-10, -20]], "close": True}

BASE = [["background", "#102030"]]


def script(*ops):
    case("script", [list(o) for o in ops])


# plain recording + replay
script(*BASE, ["point", [1, 2], P0], ["line", [0, 0], [3, 4], P1], ["solid_lines", [[[0, 0], [1, 1]], [[2, 2], [3, 3]]], P0],
       ["path", CURVY, P2], ["polygon", [[0, 0], [5, 0], [5, 5]], P1], ["polygon", [], P1],
       ["filled_paths", [rect_path(0, 0, 10, 10), rect_path(2, 2, 4, 4)], P0], ["filled_paths", [], P0],
       ["player", "shared"], ["records"], ["replay", None], ["bbox"])
script(["player", "copy"], ["replay", None], ["bbox"], ["records"])
script(["point", [0, 0], P0], ["player", "copy"], ["replay", {"props": OVR}])
script(["point", [0, 0], P0], ["line", [0, 0], [1, 0], P1], ["player", "copy"],
       ["replay", {"hide_layer": "L1"}], ["replay", {"hide_layer": "nope", "props": OVR}])
# same property tuple but different handle: stored properties dedupe on first 4
script(["point", [0, 0], P0], ["point", [1, 1], P0[:4] + ["B7"]], ["player", "copy"], ["replay", None], ["records"])
# image record
IMG = ["image", 4, 3, [2, 0, 0, 0, 0, -2, 0, 0, 0, 0, 1, 0, 5, 7, 0, 1], [[0, 0], [4, 0], [4, 3], [0, 3]], P0]
script(IMG, ["player", "copy"], ["records"], ["replay", None], ["transform", [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 0, 1]],
       ["records"], ["replay", None], ["bbox"])
# transform / bbox update
script(["line", [0, 0], [200, 100], P0], ["path", CURVY, P1], ["player", "copy"], ["bbox"],
       ["transform", [0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 3, 4, 0, 1]], ["bbox"], ["records"],
       ["transform", [1, 2, 3]], ["bbox"])
script(["player", "copy"], ["bbox"], ["transform", [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]], ["bbox"])
script(["polygon", [[0, 0], [200, 0], [200, 100], [0, 100]], P0], ["player", "copy"], ["bbox"])

# 811b cropping tests
for cx in [((0, 0), (0, 0)), ((0, 0), (0, 1)), ((0, 0), (1, 0))]:
    script(["point", [0, 0], P0], ["player", "copy"], ["crop", list(cx[0]), list(cx[1]), 1])
script(["point", [1000, 1000], P0], ["line", [100, 0], [100, 100], P0], ["path", VERTS, P0], ["player", "shared"],
       ["crop", [0, 0], [100, 100], 1], ["records"])
script(["point", [50, 50], P0], ["player", "shared"], ["snapshot"], ["crop", [0, 0], [100, 100], 1], ["ident"])
SQ = {"from_vertices": [[-50, -50], [50, -50], [50, 50], [-50, 50]], "close": True}
HO = {"from_vertices": [[-25, -25], [25, -25], [25, 25], [-25, 25]], "close": True}
script(["filled_paths", [SQ, HO], P0], ["player", "shared"], ["snapshot"], ["crop", [0, 0], [100, 100], 1],
       ["ident"], ["records"])
script(["filled_paths", [SQ, CLOSED], P0], ["player", "shared"], ["snapshot"], ["crop", [0, 0], [100, 100], 1],
       ["ident"], ["records"])
script(["filled_paths", [SQ, HOLE_OUT], P0], ["player", "shared"], ["crop", [0, 0], [100, 100], 1], ["records"])
script(["filled_paths", [HOLE_OUT], P0], ["player", "shared"], ["crop", [0, 0], [100, 100], 1], ["records"])
# mixed record kinds, partially/fully inside/outside
MIX = [["point", [5, 5], P0], ["point", [500, 5], P0], ["line", [-50, 50], [150, 50], P1],
       ["line", [-50, -50], [-10, -10], P1], ["solid_lines", [[[-10, 10], [30, 10]], [[200, 0], [300, 0]],
                                                              [[50, 50], [60, 60]]], P2],
       ["path", CURVY, P0], ["path", MULTI, P1], ["path", rect_path(50, 50, 150, 150), P2],
       ["polygon", [[-20, -20], [60, -20], [60, 60], [-20, 60]], P0],
       ["polygon", [[-20, 20], [20, 20], [0, 120]], P1],
       ["filled_paths", [rect_path(-10, -10, 60, 60), rect_path(10, 10, 20, 20)], P2], IMG]
for crop in [([0, 0], [100, 100], 1), ([0, 0], [100, 100], 0.01), ([20, 20], [60, 40], 0.5),
             ([100, 100], [0, 0], 1), ([-1000, -1000], [1000, 1000], 1), ([0, 0], [1e-13, 5], 1)]:
    script(*MIX, ["player", "copy"], ["crop", crop[0], crop[1], crop[2]], ["records"], ["bbox"], ["replay", None])
script(*MIX, ["player", "shared"], ["snapshot"], ["crop", [0, 0], [100, 100], 1], ["ident"])
script(["player", "copy"], ["crop", [0, 0], [10, 10], 1], ["records"], ["bbox"])

# 811c viewport selection (status values, None = attribute unset)
for sts in ([1, 2], [1, 1, 2], [2, 3], [1, None, 3], [1, -1, 2], [1, 3, 2], [], [0, -1], [1], [None], [None, 1],
            [3, 2, 1], [2, 1, 1, 0, -1, 5], [0, 1], [None, None, 2]):
    case("viewports", sts)


class Collector(BackendInterface):
    def __init__(self):
        self.out = []

    def configure(self, config):
        pass

    def enter_entity(self, entity, properties):
        pass

    def exit_entity(self, entity):
        pass

    def clear(self):
        pass

    def finalize(self):
        pass

    def set_background(self, color):
        self.out.append(["bgcolor", color])

    def draw_point(self, pos, properties):
        self.out.append(["point", list(pos), jp(properties)])

    def draw_line(self, start, end, properties):
        self.out.append(["line", list(start), list(end), jp(properties)])

    def draw_solid_lines(self, lines, properties):
        self.out.append(["solid_lines", [[list(a), list(b)] for a, b in lines], jp(properties)])

    def draw_path(self, path, properties):
        self.out.append(["path", jpath(path), jp(properties)])

    def draw_filled_paths(self, paths, properties):
        self.out.append(["filled_path", [jpath(p) for p in paths], jp(properties)])

    def draw_filled_polygon(self, points, properties):
        self.out.append(["filled_polygon", [list(v) for v in points.vertices()], jp(properties)])

    def draw_image(self, image_data, properties):
        w, h = image_data.image_size()
        self.out.append(["image", [w, h], list(image_data.transform),
                         [list(v) for v in image_data.pixel_boundary_path.vertices()], jp(properties)])


def jp(p):
    return [p.color, p.lineweight, p.layer, p.pen, p.handle]


def jpath(p):
    return {"v": [list(v) for v in p.control_vertices()], "c": [int(c) for c in p.command_codes()]}


def bp(v):
    return BackendProperties(color=v[0], lineweight=v[1], layer=v[2], pen=v[3], handle=v[4])


def to_path(spec):
    if "from_vertices" in spec:
        return NumpyPath2d.from_vertices([Vec2(v) for v in spec["from_vertices"]], close=spec["close"])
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
    return NumpyPath2d(p)


def dump_records(player):
    out = []
    for r in player.records:
        if isinstance(r, (R.PointsRecord, R.SolidLinesRecord)):
            data = [list(v) for v in (r.points if isinstance(r, R.PointsRecord) else r.lines).vertices()]
        elif isinstance(r, R.PathRecord):
            data = jpath(r.path)
        elif isinstance(r, R.FilledPathsRecord):
            data = [jpath(p) for p in r.paths]
        else:
            data = [[list(v) for v in r.boundary.vertices()], list(r.image_data.transform)]
        out.append([type(r).__name__, data, r.handle])
    return out


def jbbox(b):
    return [True, list(b.extmin), list(b.extmax)] if b.has_data else [False]


def run_script(ops):
    rec = R.Recorder()
    player = None
    snap = ([], [])
    out = []
    for o in ops:
        name = o[0]
        try:
            if name == "background":
                rec.set_background(o[1])
                v = None
            elif name == "point":
                rec.draw_point(Vec2(o[1]), bp(o[2]))
                v = None
            elif name == "line":
                rec.draw_line(Vec2(o[1]), Vec2(o[2]), bp(o[3]))
                v = None
            elif name == "solid_lines":
                rec.draw_solid_lines([(Vec2(a), Vec2(b)) for a, b in o[1]], bp(o[2]))
                v = None
            elif name == "path":
                rec.draw_path(to_path(o[1]), bp(o[2]))
                v = None
            elif name == "polygon":
                rec.draw_filled_polygon(NumpyPoints2d([Vec2(p) for p in o[1]]), bp(o[2]))
                v = None
            elif name == "filled_paths":
                rec.draw_filled_paths([to_path(p) for p in o[1]], bp(o[2]))
                v = None
            elif name == "image":
                img = ImageData(np.zeros((o[2], o[1], 4), dtype=np.uint8), Matrix44(o[3]),
                                NumpyPoints2d([Vec2(p) for p in o[4]]))
                rec.draw_image(img, bp(o[5]))
                v = None
            elif name == "player":
                player = rec.player()
                if o[1] == "copy":
                    player = player.copy()
                v = player.has_shared_recordings
            elif name == "snapshot":
                recs = list(player.records)
                paths = [p for r in recs if isinstance(r, R.FilledPathsRecord) for p in r.paths]
                snap = (recs, paths)
                v = None
            elif name == "ident":
                v = []
                for r in player.records:
                    paths = []
                    if isinstance(r, R.FilledPathsRecord):
                        paths = [any(q is p for q in snap[1]) for p in r.paths]
                    v.append([any(r is s for s in snap[0]), paths])
            elif name == "crop":
                player.crop_rect(tuple(o[1]), tuple(o[2]), o[3])
                v = len(player.records)
            elif name == "transform":
                player.transform(Matrix44(o[1]))
                v = None
            elif name == "bbox":
                v = jbbox(player.bbox())
            elif name == "records":
                v = dump_records(player)
            elif name == "replay":
                c = Collector()
                if o[1] is None:
                    player.replay(c)
                else:
                    spec = o[1]

                    def over(p, spec=spec):
                        vis = spec.get("hide_layer") != p.layer
                        return R.Override(bp(spec["props"]) if spec.get("props") else p, vis)

                    player.replay(c, over)
                v = c.out
            else:
                raise AssertionError(name)
        except Exception as e:  # noqa: BLE001
            out.append({"error": type(e).__name__})
            break
        out.append(v)
    return out


def run_viewports(status):
    class F:
        def __init__(self):
            self.vps = []

        def draw_viewport(self, vp):
            self.vps.append(vp)

    vps = []
    for s in status:
        attribs = {"id": 2} if s is None else {"status": s, "id": 2}
        vps.append(Viewport.new(dxfattribs=attribs))
    f = F()
    _draw_viewports(f, list(vps))
    return [next(i for i, v in enumerate(vps) if v is vp) for vp in f.vps]


def expected(case):
    fn, args = case["fn"], case["args"]
    if fn == "script":
        return run_script(args[0])
    return run_viewports(args[0])


def test_recorder_and_viewports_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
