# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.upright (251_upright) and
ezdxf.explode.virtual_boundary_path_entities (250_virtual_boundary_path_entities).
Python is the live oracle; Rust side is `entity_ops_runner`.
"""
from __future__ import annotations

import json

import pytest

from ezdxf.entities import (
    Arc,
    Circle,
    Ellipse,
    Hatch,
    Insert,
    LWPolyline,
    Polyline,
    Solid,
    Text,
    Trace,
)
from ezdxf.entities.polyline import DXFVertex
from ezdxf.entities.boundary_paths import PolylinePath
from ezdxf.explode import virtual_boundary_path_entities
from ezdxf.math import Vec2, Vec3
from ezdxf.upright import upright

from ._bridge import assert_parity

CLASSES = {
    "CIRCLE": Circle,
    "ARC": Arc,
    "SOLID": Solid,
    "TRACE": Trace,
    "INSERT": Insert,
    "ELLIPSE": Ellipse,
    "LWPOLYLINE": LWPolyline,
    "POLYLINE": Polyline,
    "HATCH": Hatch,
    "TEXT": Text,
}
FLIPPED = [0, 0, -1]


def err(exc):
    return {"error": type(exc).__name__}


def conv(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, Vec2):
        return [v.x, v.y, 0.0]
    return v


def attribs_of(e, skip=("handle", "owner")):
    return {
        k: conv(v)
        for k, v in e.dxf.all_existing_dxf_attribs().items()
        if k not in skip
    }


def build_edge_path(hatch, edges):
    path = hatch.paths.add_edge_path()
    for e in edges:
        k = e["type"]
        if k == "line":
            path.add_line(e["start"], e["end"])
        elif k == "arc":
            path.add_arc(
                e["center"], e["radius"], e["start_angle"], e["end_angle"], e["ccw"]
            )
        elif k == "ellipse":
            path.add_ellipse(
                e["center"],
                e["major_axis"],
                e["ratio"],
                e["start_angle"],
                e["end_angle"],
                e["ccw"],
            )
        elif k == "spline":
            path.add_spline(
                fit_points=e.get("fit_points"),
                control_points=e.get("control_points"),
                knot_values=e.get("knot_values"),
                weights=e.get("weights"),
                degree=e.get("degree", 3),
                periodic=0,
                start_tangent=e.get("start_tangent"),
                end_tangent=e.get("end_tangent"),
            )


def build_hatch(attribs, paths):
    h = Hatch.new(dxfattribs=attribs)
    for p in paths:
        if p["type"] == "polyline":
            h.paths.add_polyline_path(
                [tuple(v) for v in p["vertices"]], is_closed=p.get("closed", True)
            )
        else:
            build_edge_path(h, p["edges"])
    return h


def dump_hatch(h):
    paths = []
    for p in h.paths:
        if isinstance(p, PolylinePath):
            paths.append(
                {
                    "type": "polyline",
                    "vertices": [[float(x) for x in v] for v in p.vertices],
                    "closed": bool(p.is_closed),
                }
            )
            continue
        edges = []
        for e in p.edges:
            n = e.type.name
            if n == "LINE":
                edges.append({"type": "line", "start": conv(e.start)[:2], "end": conv(e.end)[:2]})
            elif n == "ARC":
                edges.append(
                    {
                        "type": "arc",
                        "center": conv(e.center)[:2],
                        "radius": e.radius,
                        "start_angle": e.start_angle,
                        "end_angle": e.end_angle,
                        "ccw": bool(e.ccw),
                    }
                )
            elif n == "ELLIPSE":
                edges.append(
                    {
                        "type": "ellipse",
                        "center": conv(e.center)[:2],
                        "major_axis": conv(e.major_axis)[:2],
                        "ratio": e.ratio,
                        "start_angle": e.start_angle,
                        "end_angle": e.end_angle,
                        "ccw": bool(e.ccw),
                    }
                )
            else:
                edges.append(
                    {
                        "type": "spline",
                        "start_tangent": None if e.start_tangent is None else conv(e.start_tangent)[:2],
                        "end_tangent": None if e.end_tangent is None else conv(e.end_tangent)[:2],
                        "degree": e.degree,
                        "knot_values": [float(k) for k in e.knot_values],
                        "weights": [float(w) for w in e.weights],
                        "control_points": [conv(v)[:2] for v in e.control_points],
                        "fit_points": [conv(v)[:2] for v in e.fit_points],
                    }
                )
        paths.append({"type": "edge", "edges": edges})
    return paths


def build_entity(d):
    ty = d["type"]
    cls = CLASSES[ty]
    e = cls.new(dxfattribs=d["attribs"])
    if ty == "LWPOLYLINE":
        e.set_points(d["points"])
    elif ty == "POLYLINE":
        for v in d["vertices"]:
            e.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    elif ty == "HATCH":
        e = build_hatch(d["attribs"], d["paths"])
    return e


def dump_entity(e):
    ty = e.dxftype()
    out = {"type": ty, "attribs": attribs_of(e)}
    if ty == "LWPOLYLINE":
        out["points"] = [[float(x) for x in p] for p in e.lwpoints]
    elif ty == "POLYLINE":
        out["vertices"] = [{"attribs": attribs_of(v)} for v in e.vertices]
    elif ty == "HATCH":
        out["paths"] = dump_hatch(e)
    return out


def f_upright(case):
    try:
        e = build_entity(case["entity"])
        before_hatch = None
        upright(e)
        out = dump_entity(e)
        return {"ok": out}
    except Exception as ex:
        return err(ex)


def f_virtual(case):
    try:
        h = build_hatch(case["attribs"], case["paths"])
        res = []
        for ents in virtual_boundary_path_entities(h):
            res.append([dump_virtual(e) for e in ents])
        return {"ok": res}
    except Exception as ex:
        return err(ex)


def dump_virtual(e):
    ty = e.dxftype()
    out = {"type": ty, "attribs": attribs_of(e)}
    if ty == "LWPOLYLINE":
        out["points"] = [[float(x) for x in p] for p in e.lwpoints]
    elif ty == "SPLINE":
        # control data is stored outside the dxf namespace
        out["knots"] = [float(k) for k in e.knots]
        out["control_points"] = [conv(Vec3(v)) for v in e.control_points]
        out["weights"] = [float(w) for w in e.weights]
        out["fit_points"] = [conv(Vec3(v)) for v in e.fit_points]
    return out


def lw(attribs, points):
    return {"type": "LWPOLYLINE", "attribs": attribs, "points": points}


PTS = [[0, 0, 1, 2, 0.5], [4, 0, 0, 0, 0], [4, 3, 3, 4, -0.25]]

UPRIGHT = [
    {"type": "CIRCLE", "attribs": {"center": [1, 2, 3], "radius": 2, "extrusion": FLIPPED, "thickness": 4}},
    {"type": "CIRCLE", "attribs": {"center": [1, 2, 3], "radius": 2}},
    {"type": "CIRCLE", "attribs": {"radius": 2, "extrusion": [0, 0, 1]}},
    {"type": "CIRCLE", "attribs": {"radius": 2, "extrusion": [0, 0, -2]}},
    {"type": "CIRCLE", "attribs": {"radius": 2, "extrusion": [1, 0, -1]}},
    {"type": "ARC", "attribs": {"center": [1, 2, 3], "radius": 2, "start_angle": 30, "end_angle": 100, "extrusion": FLIPPED}},
    {"type": "ARC", "attribs": {"radius": 2, "start_angle": -30, "end_angle": -100, "extrusion": FLIPPED}},
    {"type": "ARC", "attribs": {"radius": 2, "extrusion": FLIPPED, "thickness": -2}},
    {"type": "SOLID", "attribs": {"vtx0": [1, 2, 3], "vtx1": [4, 5, 6], "vtx3": [7, 8, 9], "extrusion": FLIPPED, "thickness": 1}},
    {"type": "TRACE", "attribs": {"vtx0": [1, 2, 3], "vtx2": [4, 5, 6], "extrusion": FLIPPED}},
    {"type": "INSERT", "attribs": {"name": "B", "insert": [1, 2, 3], "rotation": 30, "xscale": 2, "zscale": 3, "extrusion": FLIPPED}},
    {"type": "INSERT", "attribs": {"name": "B", "extrusion": FLIPPED}},
    {"type": "ELLIPSE", "attribs": {"center": [1, 2, 0], "major_axis": [2, 0, 0], "ratio": 0.5, "start_param": 0.5, "end_param": 2.0, "extrusion": FLIPPED}},
    {"type": "ELLIPSE", "attribs": {"center": [1, 2, 0], "major_axis": [2, 0, 0], "ratio": 0.5, "extrusion": FLIPPED}},
    lw({"extrusion": FLIPPED, "elevation": 2.0, "thickness": 3.0}, PTS),
    lw({"extrusion": FLIPPED}, PTS),
    lw({"extrusion": FLIPPED}, []),
    lw({"elevation": 2.0}, PTS),
    {
        "type": "POLYLINE",
        "attribs": {"extrusion": FLIPPED, "elevation": [0, 0, 2.0], "thickness": 1.0},
        "vertices": [
            {"attribs": {"location": [1, 2, 0], "bulge": 0.5}},
            {"attribs": {"location": [3, 4, 0]}},
        ],
    },
    {
        "type": "POLYLINE",
        "attribs": {"extrusion": FLIPPED, "flags": 8},
        "vertices": [{"attribs": {"location": [1, 2, 3]}}],
    },
    {
        "type": "POLYLINE",
        "attribs": {"extrusion": FLIPPED, "flags": 16},
        "vertices": [{"attribs": {"location": [1, 2, 3]}}],
    },
    {"type": "TEXT", "attribs": {"text": "x", "extrusion": FLIPPED}},
    {
        "type": "HATCH",
        "attribs": {"extrusion": FLIPPED, "elevation": [0, 0, 2.0]},
        "paths": [
            {"type": "polyline", "vertices": [[0, 0, 0.5], [1, 0, 0], [1, 1, -0.5]], "closed": True},
            {
                "type": "edge",
                "edges": [
                    {"type": "line", "start": [0, 0], "end": [1, 2]},
                    {"type": "arc", "center": [1, 1], "radius": 2, "start_angle": 10, "end_angle": 120, "ccw": True},
                    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5, "start_angle": 20, "end_angle": 200, "ccw": False},
                    {
                        "type": "spline",
                        "control_points": [[0, 0], [1, 2], [2, 0], [3, 3]],
                        "fit_points": [[0, 0], [3, 3]],
                        "knot_values": [0, 0, 0, 0, 1, 1, 1, 1],
                        "start_tangent": [1, 0],
                        "end_tangent": [0, 1],
                    },
                ],
            },
        ],
    },
    {
        "type": "HATCH",
        "attribs": {"extrusion": FLIPPED},
        "paths": [
            {
                "type": "edge",
                "edges": [
                    {
                        "type": "spline",
                        "control_points": [[0, 0], [1, 2], [2, 0], [3, 3]],
                        "knot_values": [0, 0, 0, 0, 1, 1, 1, 1],
                    }
                ],
            }
        ],
    },
    {"type": "HATCH", "attribs": {}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}]},
]

HATCH_ATTRIBS = [
    {},
    {"layer": "H", "color": 3},
    {"elevation": [0, 0, 2.5], "extrusion": FLIPPED, "linetype": "DASHED"},
    {"extrusion": [1, 1, 1], "elevation": [0, 0, 1.0], "lineweight": 35},
]

HATCH_PATHS = [
    [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0.5], [1, 1, 0]], "closed": True}],
    [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]], "closed": False}],
    [
        {
            "type": "edge",
            "edges": [
                {"type": "line", "start": [0, 0], "end": [1, 2]},
                {"type": "arc", "center": [1, 1], "radius": 2, "start_angle": 10, "end_angle": 120, "ccw": True},
            ],
        }
    ],
    [
        {
            "type": "edge",
            "edges": [
                {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5, "start_angle": 0, "end_angle": 360, "ccw": True},
                {"type": "ellipse", "center": [0, 0], "major_axis": [1, 0], "ratio": 0.25, "start_angle": 30, "end_angle": 250, "ccw": False},
            ],
        }
    ],
    [
        {
            "type": "edge",
            "edges": [
                {
                    "type": "spline",
                    "control_points": [[0, 0], [1, 2], [2, 0], [3, 3]],
                    "fit_points": [[0, 0], [3, 3]],
                    "knot_values": [0, 0, 0, 0, 1, 1, 1, 1],
                    "weights": [1, 2, 1, 1],
                    "start_tangent": [1, 0],
                    "end_tangent": [0, 1],
                    "degree": 3,
                },
                {
                    "type": "spline",
                    "control_points": [[0, 0], [1, 2], [2, 0]],
                    "knot_values": [0, 0, 0, 1, 1, 1],
                    "degree": 2,
                },
            ],
        }
    ],
    [],
    [
        {"type": "polyline", "vertices": [[0, 0, 0], [2, 0, 0], [2, 2, 0]], "closed": True},
        {"type": "edge", "edges": [{"type": "line", "start": [0, 0], "end": [1, 1]}]},
    ],
]


def virtual_cases():
    out = []
    for attribs in HATCH_ATTRIBS:
        for paths in HATCH_PATHS:
            out.append({"ty": "virtual_boundary_paths", "attribs": attribs, "paths": paths})
    return out


def upright_cases():
    # canonical dumps carry the defaults `Entity.new()` materialises (layer)
    return [
        {"ty": "upright", "entity": dump_entity(build_entity(e))} for e in UPRIGHT
    ]


def expected(case):
    fn = f_upright if case["ty"] == "upright" else f_virtual
    return json.loads(json.dumps(fn(case)))


@pytest.mark.parametrize("name,maker", [("up", upright_cases), ("vb", virtual_cases)])
def test_entity_ops_upright(name, maker, tmp_path):
    cases = [dict(c, id=f"{name}{i}") for i, c in enumerate(maker())]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")
