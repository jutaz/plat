# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.select (Window/Circle/Polygon shapes, bbox_inside/outside/
overlap, bbox_crosses_fence, point_in_bbox, bbox_chained, PlanarSearchIndex)
over explicit entity lists. Python is the live oracle; Rust is `select_runner`.
Selections cross the bridge as entity indices.
"""
from __future__ import annotations

import ezdxf
import pytest
from ezdxf import select
from ezdxf.entities import factory

from ._bridge import assert_parity

ENTS = [
    {"type": "POINT", "attribs": {"location": [0, 1, 0]}},
    {"type": "CIRCLE", "attribs": {"center": [0, 0, 0], "radius": 5}},
    {"type": "LINE", "attribs": {"start": [-1, -1, 0], "end": [1, 1, 0]}},
    {"type": "LWPOLYLINE", "attribs": {"flags": 1}, "points": [[-2, -2, 0, 0, 0], [2, -2, 0, 0, 0], [2, 2, 0, 0, 0], [-2, 2, 0, 0, 0]]},
    {"type": "RAY", "attribs": {}},
]
LINE_DIAG = {"type": "LINE", "attribs": {"start": [-2, -2, 0], "end": [2, 2, 0]}}


def build(spec):
    e = factory.new(spec["type"], dxfattribs=spec.get("attribs", {}))
    if spec["type"] == "LWPOLYLINE":
        e.set_points(spec["points"])
    return e


def shape_of(s):
    k = s["kind"]
    if k == "window":
        return select.Window(s["p1"], s["p2"])
    if k == "circle":
        return select.Circle(s["center"], s["radius"])
    return select.Polygon(s["vertices"])


def idx(ents, selection):
    ids = [id(e) for e in selection]
    return [i for i, e in enumerate(ents) if id(e) in ids]


def expected(case):
    try:
        ents = [build(s) for s in case["entities"]]
        ty = case["ty"]
        if ty in ("inside", "outside", "overlap"):
            fn = {"inside": select.bbox_inside, "outside": select.bbox_outside, "overlap": select.bbox_overlap}[ty]
            return {"ok": idx(ents, fn(shape_of(case["shape"]), ents))}
        if ty == "fence":
            return {"ok": idx(ents, select.bbox_crosses_fence(case["vertices"], ents))}
        if ty == "point":
            return {"ok": idx(ents, select.point_in_bbox(case["location"], ents))}
        if ty == "chained":
            pos = {id(e): i for i, e in enumerate(ents)}  # keep selection order
            return {"ok": [pos[id(e)] for e in select.bbox_chained(ents[case["start"]], ents)]}
        psi = select.PlanarSearchIndex(ents)
        if ty == "psi_circle":
            return {"ok": sorted(idx(ents, psi.detection_point_in_circle(case["center"], case["radius"])))}
        if ty == "psi_rect":
            return {"ok": sorted(idx(ents, psi.detection_point_in_rect(case["p1"], case["p2"])))}
        raise AssertionError(ty)
    except Exception as exc:
        return {"error": type(exc).__name__}


def win(p1, p2):
    return {"kind": "window", "p1": p1, "p2": p2}


def circ(c, r):
    return {"kind": "circle", "center": c, "radius": r}


def poly(v):
    return {"kind": "polygon", "vertices": v}


SHAPES = {
    "win_big": win([-5, -5], [5, 5]),
    "win_pt": win([-1, 0], [1, 2]),
    "win_pt_line": win([-1, -1], [1, 1]),
    "win_far": win([6, 6], [7, 7]),
    "win_touch": win([5, 5], [6, 6]),
    "win_ov": win([0, 0], [2, 2]),
    "circ_big": circ([0, 0], 10),
    "circ_far": circ([7, 7], 1),
    "circ_1": circ([0, 0], 1),
    "circ_2": circ([0, 0], 2),
    "circ_off": circ([1, 0], 1),
    "circ_line": circ([-1, 1], 1),
    "circ_7": circ([7, 0], 1),
    "poly_big": poly([[-5, -5], [5, -5], [5, 5], [-5, 5]]),
    "poly_sq2": poly([[-2, -2], [2, -2], [2, 2], [-2, 2]]),
    "poly_concave": poly([[-10, -10], [10, -10], [10, 10], [0, 0], [-10, 10]]),
    "poly_far": poly([[6, 6], [7, 6], [7, 7], [6, 7]]),
    "poly_tri": poly([[0, 0], [1, 0], [1, 1]]),
    "poly_tri2": poly([[-1, -3], [1, -3], [0, 3]]),
    "poly_small": poly([[-1, -1], [1, -1], [1, 1], [-1, 1]]),
    "poly_concave2": poly([[-10, -10], [-10, -20], [20, -20], [20, 20], [10, 20], [10, -10]]),
    "poly_closed": poly([[-5, -5], [5, -5], [5, 5], [-5, -5]]),
    "poly_bad2": poly([[0, 0], [0, 0], [0, 0]]),
    "poly_bad1": poly([[0, 0]]),
}

FENCES = {
    "h": [[-5, 0], [5, 0]],
    "point_h": [[-5, 1], [5, 1]],
    "closed": [[-9, -9], [-9, 9], [9, 9], [-9, 9], [-9, -9]],
    "corner": [[0, 10], [10, 0]],
    "bad": [[0, 0]],
    "empty": [],
    "diag": [[-3, 3], [3, -3], [4, 4]],
}

LISTS = {
    "all": ENTS,
    "point": ENTS[:1],
    "circle": ENTS[1:2],
    "line": ENTS[2:3],
    "lw": ENTS[3:4],
    "diag": [LINE_DIAG],
    "empty": [],
}


def cases():
    out = []
    for sk, shape in SHAPES.items():
        for ty in ("inside", "outside", "overlap"):
            for lk, ents in LISTS.items():
                out.append({"id": f"{ty}:{sk}:{lk}", "ty": ty, "shape": shape, "entities": ents})
    for fk, v in FENCES.items():
        for lk, ents in LISTS.items():
            out.append({"id": f"fence:{fk}:{lk}", "ty": "fence", "vertices": v, "entities": ents})
    for loc in ([0, 1], [0, 0], [10, 10], [2, 2]):
        out.append({"id": f"point:{loc}", "ty": "point", "location": loc, "entities": ENTS})
    chain = [
        {"type": "LINE", "attribs": {"start": [x, 0, 0], "end": [x + 1.01, 1, 0]}} for x in range(10)
    ]
    out.append({"id": "chained:10", "ty": "chained", "start": 9, "entities": chain})
    out.append({"id": "chained:mixed", "ty": "chained", "start": 0, "entities": ENTS + chain})
    out.append({"id": "chained:badstart", "ty": "chained", "start": 20, "entities": chain})
    for r in (1, 2, 8):
        out.append({"id": f"psi_circle:{r}", "ty": "psi_circle", "center": [0, 0], "radius": r, "entities": ENTS})
    for p1, p2 in (([-1, -1], [1, 1]), ([-5, -5], [5, 5]), ([9, 9], [10, 10])):
        out.append({"id": f"psi_rect:{p1}", "ty": "psi_rect", "p1": p1, "p2": p2, "entities": ENTS})
    for c in out:
        c["lane"] = "select"
    return out


def test_select_parity(tmp_path):
    assert_parity(cases(), expected, tmp_path, pkg="dxf-select", bin="select_runner")
