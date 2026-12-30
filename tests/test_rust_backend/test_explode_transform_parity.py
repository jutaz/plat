# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: entity level `transform(m)` (DXFGraphic.transform overrides).

Python is the live oracle; the Rust side is `explode_runner` (case "transform").
Covers the entity-level parts of test_537_transform, test_242_random_transform
(deterministic matrices instead of random ones) and test_229c_hatch_transformations.
"""
from __future__ import annotations

import json
import math

import pytest

from ezdxf.entities import (
    Arc,
    AttDef,
    Attrib,
    Circle,
    Dimension,
    Ellipse,
    Face3d,
    Hatch,
    Insert,
    Leader,
    LWPolyline,
    Mesh,
    MText,
    Point,
    Polyline,
    Ray,
    Shape,
    Solid,
    Spline,
    Text,
    Trace,
    XLine,
    Line,
    Viewport,
)
from ezdxf.entities.dimension import ArcDimension
from ezdxf.entities.pattern import Pattern, PatternLine
from ezdxf.entities.polyline import DXFVertex
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags
from .test_entity_ops_upright_parity import (
    attribs_of,
    build_hatch,
    conv,
    dump_hatch,
    err,
)

CLASSES = {
    "LINE": Line,
    "POINT": Point,
    "CIRCLE": Circle,
    "ARC": Arc,
    "ELLIPSE": Ellipse,
    "LWPOLYLINE": LWPolyline,
    "POLYLINE": Polyline,
    "SPLINE": Spline,
    "TEXT": Text,
    "MTEXT": MText,
    "INSERT": Insert,
    "SOLID": Solid,
    "TRACE": Trace,
    "3DFACE": Face3d,
    "HATCH": Hatch,
    "MESH": Mesh,
    "LEADER": Leader,
    "DIMENSION": Dimension,
    "ARC_DIMENSION": ArcDimension,
    "ATTRIB": Attrib,
    "ATTDEF": AttDef,
    "XLINE": XLine,
    "RAY": Ray,
    "SHAPE": Shape,
    "VIEWPORT": Viewport,
}


def build_entity(d):
    ty = d["type"]
    if ty == "HATCH":
        e = build_hatch(d["attribs"], d["paths"])
        if d.get("pattern") is not None:
            e.pattern = Pattern([PatternLine(*line) for line in d["pattern"]])
        return e
    e = CLASSES[ty].new(dxfattribs=d["attribs"])
    if ty == "LWPOLYLINE":
        e.set_points(d["points"])
    elif ty == "POLYLINE":
        for v in d["vertices"]:
            e.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    elif ty == "SPLINE":
        e.control_points = d["control_points"]
        e.fit_points = d["fit_points"]
        if d.get("knots"):
            e.knots = d["knots"]
        if d.get("weights"):
            e.weights = d["weights"]
    elif ty == "MPOLYGON":
        out["paths"] = dump_hatch(e)
        if e.proxy_graphic is not None:
            out["proxy_graphic"] = list(e.proxy_graphic)
        if e.xdata is not None:
            out["xdata"] = [[appid, freeze_tags(tags)] for appid, tags in e.xdata.data.items()]
    elif ty in ("LEADER", "MESH"):
        e.vertices = d["vertices"]
    elif ty == "MTEXT":
        e.text = d.get("text", "")
    elif ty == "INSERT":
        for a in d.get("attrib_entities", []):
            e.attribs.append(Attrib.new(dxfattribs=a))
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
        out["pattern"] = (
            None
            if e.pattern is None
            else [
                [
                    line.angle,
                    [line.base_point.x, line.base_point.y],
                    [line.offset.x, line.offset.y],
                    [float(d) for d in line.dash_length_items],
                ]
                for line in e.pattern.lines
            ]
        )
        if e.seeds is not None:
            out["seeds"] = [[float(s[0]), float(s[1])] for s in e.seeds]
        if e.gradient is not None:
            out["gradient"] = {
                "kind": e.gradient.kind,
                "number_of_colors": e.gradient.number_of_colors,
                "color1": list(e.gradient.color1),
                "aci1": e.gradient.aci1,
                "color2": list(e.gradient.color2),
                "aci2": e.gradient.aci2,
                "one_color": e.gradient.one_color,
                "rotation": e.gradient.rotation,
                "centered": e.gradient.centered,
                "tint": e.gradient.tint,
                "name": e.gradient.name,
            }
        if e.proxy_graphic is not None:
            out["proxy_graphic"] = list(e.proxy_graphic)
        if e.xdata is not None:
            out["xdata"] = [[appid, freeze_tags(tags)] for appid, tags in e.xdata.data.items()]
    elif ty == "SPLINE":
        out["control_points"] = [conv(Vec3(v)) for v in e.control_points]
        out["fit_points"] = [conv(Vec3(v)) for v in e.fit_points]
        out["knots"] = [float(k) for k in e.knots]
        out["weights"] = [float(w) for w in e.weights]
    elif ty in ("LEADER", "MESH"):
        out["vertices"] = [conv(Vec3(v)) for v in e.vertices]
    elif ty == "MTEXT":
        out["text"] = e.text
    elif ty == "INSERT":
        out["attrib_entities"] = [attribs_of(a) for a in e.attribs]
    return out


def f_transform(case):
    try:
        e = build_entity(case["entity"])
        e.transform(Matrix44(case["matrix"]))
        return {"ok": dump_entity(e)}
    except Exception as ex:
        return err(ex)


def expected(case):
    return json.loads(json.dumps(f_transform(case)))


def mat(m):
    return [float(x) for x in m]


def chain(*ms):
    return Matrix44.chain(*ms)


MATRICES = {
    "identity": Matrix44(),
    "translate": Matrix44.translate(1.5, -2.0, 3.25),
    "uniform": Matrix44.scale(2.5, 2.5, 2.5),
    "uniform_neg": Matrix44.scale(-2, -2, -2),
    "nonuniform": Matrix44.scale(2, 3, 1),
    "nonuniform_z": Matrix44.scale(1, 1, 4),
    "rot_z": Matrix44.z_rotate(0.7),
    "rot_z_90": Matrix44.z_rotate(math.pi / 2),
    "rot_x": Matrix44.x_rotate(0.6),
    "rot_x_90": Matrix44.x_rotate(math.pi / 2),
    "axis_rot": Matrix44.axis_rotate((1, 1, 1), 0.5),
    "mirror_x": Matrix44.scale(-1, 1, 1),
    "mirror_y": Matrix44.scale(1, -1, 1),
    "mirror_z": Matrix44.scale(1, 1, -1),
    "mirror_xy_rot": chain(Matrix44.scale(-1.5, 1.5, 1.5), Matrix44.z_rotate(0.4)),
    "srt": chain(
        Matrix44.scale(2, 2, 2), Matrix44.z_rotate(0.3), Matrix44.translate(4, 5, 6)
    ),
    "nonuniform_rot": chain(
        Matrix44.scale(2, 0.5, 1), Matrix44.z_rotate(0.6), Matrix44.translate(1, 1, 0)
    ),
    "nonuniform_mirror": chain(Matrix44.scale(-2, 1, 1), Matrix44.z_rotate(0.3)),
    "shear": Matrix44.shear_xy(0.4, 0.1),
    "degenerate": Matrix44.scale(1, 0, 1),
}

FLIPPED = [0, 0, -1]
TILTED = [1, 1, 1]
V3 = [1, 2, 3]

LW_PTS = [[0, 0, 1, 2, 0], [4, 0, 0.5, 0.5, 0], [4, 3, 0, 0, 0]]
LW_BULGE = [[0, 0, 1, 2, 0.5], [4, 0, 0, 0, 0], [4, 3, 3, 4, -0.25]]

SPLINE_PTS = [[0, 0, 0], [1, 2, 0.5], [2, 0, 1], [3, 3, 2]]


def hatch(attribs, paths, pattern=None):
    return {"type": "HATCH", "attribs": attribs, "paths": paths, "pattern": pattern}


EDGES_ALL = [
    {"type": "line", "start": [0, 0], "end": [1, 2]},
    {"type": "arc", "center": [1, 1], "radius": 2, "start_angle": 10, "end_angle": 120, "ccw": True},
    {"type": "arc", "center": [1, 1], "radius": 2, "start_angle": 0, "end_angle": 360, "ccw": True},
    {"type": "arc", "center": [0, 1], "radius": 1.5, "start_angle": 200, "end_angle": 100, "ccw": False},
    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5, "start_angle": 20, "end_angle": 200, "ccw": False},
    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5, "start_angle": 0, "end_angle": 360, "ccw": True},
    {
        "type": "spline",
        "control_points": [[0, 0], [1, 2], [2, 0], [3, 3]],
        "fit_points": [[0, 0], [3, 3]],
        "knot_values": [0, 0, 0, 0, 1, 1, 1, 1],
        "weights": [1, 2, 1, 1],
        "start_tangent": [1, 0],
        "end_tangent": [0, 1],
    },
]
PATTERN = [
    [45, [0.5, 0.25], [-0.25, 0.1767766953], [0.5, -0.25, 0.0]],
    [135, [1.0, 2.0], [0.3, 0.7], []],
]
H_POLY = {"type": "polyline", "vertices": [[0, 0, 0], [4, 0, 0], [4, 3, 0], [0, 3, 0]], "closed": True}
H_BULGE = {"type": "polyline", "vertices": [[0, 0, 0.5], [4, 0, 0], [4, 3, -0.25]], "closed": True}
H_EDGE = {"type": "edge", "edges": EDGES_ALL}

ENTITIES = [
    {"type": "LINE", "attribs": {"start": [0, 0, 0], "end": [1, 2, 3]}},
    {"type": "LINE", "attribs": {"start": V3, "end": [4, 5, 6], "thickness": 2, "extrusion": TILTED}},
    {"type": "LINE", "attribs": {"start": V3, "end": [4, 5, 6], "thickness": -2, "extrusion": FLIPPED}},
    {"type": "LINE", "attribs": {"start": V3, "end": [4, 5, 6], "thickness": 1.0, "extrusion": [0, 0, 0]}},
    {"type": "POINT", "attribs": {"location": V3}},
    {"type": "POINT", "attribs": {"location": V3, "thickness": 1.5, "extrusion": FLIPPED}},
    {"type": "CIRCLE", "attribs": {"center": [1, 2, 0], "radius": 2}},
    {"type": "CIRCLE", "attribs": {"center": V3, "radius": 2, "extrusion": FLIPPED, "thickness": 1}},
    {"type": "CIRCLE", "attribs": {"center": V3, "radius": 2, "extrusion": TILTED, "thickness": -1}},
    {"type": "ARC", "attribs": {"center": [1, 2, 0], "radius": 2, "start_angle": 30, "end_angle": 100}},
    {"type": "ARC", "attribs": {"center": V3, "radius": 2, "start_angle": 300, "end_angle": 100, "extrusion": FLIPPED}},
    {"type": "ARC", "attribs": {"center": V3, "radius": 2, "start_angle": 0, "end_angle": 360, "extrusion": TILTED}},
    {"type": "ARC", "attribs": {"center": V3, "radius": 2, "start_angle": 0, "end_angle": 180}},
    {"type": "ELLIPSE", "attribs": {"center": V3, "major_axis": [2, 0, 0], "ratio": 0.5}},
    {"type": "ELLIPSE", "attribs": {"center": V3, "major_axis": [2, 1, 0], "ratio": 0.4, "start_param": 0.5, "end_param": 2.0}},
    {"type": "ELLIPSE", "attribs": {"center": V3, "major_axis": [1, 0, 0], "ratio": 0.3, "extrusion": FLIPPED, "start_param": 1.0, "end_param": 4.0}},
    {"type": "ELLIPSE", "attribs": {"center": V3, "major_axis": [1, 1, 1], "ratio": 0.7, "extrusion": [1, -1, 0], "start_param": 0.1, "end_param": 3.0}},
    {"type": "LWPOLYLINE", "attribs": {"elevation": 2.0, "const_width": 0.5, "thickness": 3.0}, "points": LW_PTS},
    {"type": "LWPOLYLINE", "attribs": {"extrusion": FLIPPED}, "points": LW_BULGE},
    {"type": "LWPOLYLINE", "attribs": {"extrusion": TILTED, "elevation": 1.0}, "points": LW_PTS},
    {"type": "LWPOLYLINE", "attribs": {"flags": 1}, "points": []},
    {
        "type": "POLYLINE",
        "attribs": {"elevation": [0, 0, 2.0], "thickness": 1.0, "default_start_width": 0.5},
        "vertices": [
            {"attribs": {"location": [1, 2, 2], "start_width": 0.5, "end_width": 1.0}},
            {"attribs": {"location": [3, 4, 2]}},
        ],
    },
    {
        "type": "POLYLINE",
        "attribs": {"extrusion": FLIPPED},
        "vertices": [
            {"attribs": {"location": [1, 2, 0], "bulge": 0.5}},
            {"attribs": {"location": [3, 4, 0]}},
        ],
    },
    {
        "type": "POLYLINE",
        "attribs": {"flags": 8},
        "vertices": [{"attribs": {"location": [1, 2, 3], "flags": 32}}, {"attribs": {"location": [4, 5, 6], "flags": 32}}],
    },
    {
        "type": "POLYLINE",
        "attribs": {"flags": 64},
        "vertices": [
            {"attribs": {"location": [1, 2, 3], "flags": 192}},
            {"attribs": {"location": [4, 5, 6], "flags": 192}},
            {"attribs": {"flags": 128, "vtx0": 1, "vtx1": 2, "vtx2": 3}},
        ],
    },
    {
        "type": "SPLINE",
        "attribs": {"degree": 3, "start_tangent": [1, 0, 0], "end_tangent": [0, 1, 1], "extrusion": [0, 0, 1]},
        "control_points": SPLINE_PTS,
        "fit_points": [[0, 0, 0], [3, 3, 2]],
        "knots": [0, 0, 0, 0, 1, 1, 1, 1],
        "weights": [],
    },
    {"type": "SPLINE", "attribs": {"degree": 3}, "control_points": SPLINE_PTS, "fit_points": [], "knots": [0, 0, 0, 0, 1, 1, 1, 1], "weights": [1, 2, 3, 4]},
    {"type": "TEXT", "attribs": {"text": "x", "insert": V3, "height": 2, "rotation": 30, "width": 0.8, "oblique": 10}},
    {"type": "TEXT", "attribs": {"text": "x", "insert": V3, "align_point": [4, 5, 3], "height": 3, "halign": 1, "extrusion": FLIPPED, "thickness": 1}},
    {"type": "TEXT", "attribs": {"text": "x", "insert": V3, "rotation": 90, "extrusion": TILTED}},
    {"type": "ATTRIB", "attribs": {"text": "x", "tag": "T", "insert": V3, "height": 2, "rotation": 45}},
    {"type": "ATTDEF", "attribs": {"text": "x", "tag": "T", "prompt": "p", "insert": V3, "height": 2}},
    {"type": "MTEXT", "attribs": {"insert": V3, "char_height": 2.0, "width": 10, "rotation": 30}, "text": "hello \\H3;big\\H2x; \\H0.25; end"},
    {"type": "MTEXT", "attribs": {"insert": V3, "char_height": 2.5, "text_direction": [0, 1, 0]}, "text": "\\H1.5;a\\H12.3456;b"},
    {"type": "MTEXT", "attribs": {"insert": V3, "char_height": 2.5, "extrusion": FLIPPED}, "text": "plain"},
    {"type": "MTEXT", "attribs": {"insert": V3, "extrusion": TILTED, "text_direction": [1, 0, -1]}, "text": "\\H100;x\\H0.00012;"},
    {"type": "INSERT", "attribs": {"name": "B", "insert": V3, "rotation": 30, "xscale": 2, "yscale": 2, "zscale": 2}},
    {"type": "INSERT", "attribs": {"name": "B", "insert": V3, "xscale": -1, "yscale": 3, "zscale": 0.5, "extrusion": FLIPPED, "rotation": 15}},
    {"type": "INSERT", "attribs": {"name": "B", "insert": V3, "extrusion": TILTED}},
    {"type": "INSERT", "attribs": {"name": "B"}},
    {
        "type": "INSERT",
        "attribs": {"name": "B", "insert": [1, 1, 0]},
        "attrib_entities": [{"tag": "T", "text": "a", "insert": [2, 2, 0], "height": 1, "rotation": 10}],
    },
    {"type": "SOLID", "attribs": {"vtx0": [0, 0, 1], "vtx1": [1, 0, 1], "vtx2": [0, 1, 1], "vtx3": [1, 1, 1], "thickness": 1}},
    {"type": "TRACE", "attribs": {"vtx0": [0, 0, 1], "vtx1": [1, 0, 1], "vtx2": [0, 1, 1], "extrusion": FLIPPED}},
    {"type": "SOLID", "attribs": {"vtx0": [0, 0, 1], "vtx1": [1, 0, 1], "extrusion": TILTED}},
    {"type": "3DFACE", "attribs": {"vtx0": [0, 0, 1], "vtx1": [1, 0, 1], "vtx2": [0, 1, 2], "vtx3": [1, 1, 3]}},
    {"type": "3DFACE", "attribs": {"vtx0": [0, 0, 1], "vtx1": [1, 0, 1], "vtx2": [0, 1, 2]}},
    {"type": "MESH", "attribs": {}, "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 1], [0, 1, 2]]},
    {"type": "LEADER", "attribs": {"normal_vector": [0, 0, 1], "horizontal_direction": [1, 0, 0]}, "vertices": [[0, 0, 0], [1, 1, 0], [2, 1, 0]]},
    {"type": "LEADER", "attribs": {"normal_vector": TILTED, "horizontal_direction": [0, 1, 0]}, "vertices": [[0, 0, 0], [1, 1, 0]]},
    {"type": "XLINE", "attribs": {"start": V3, "unit_vector": [1, 1, 0]}},
    {"type": "RAY", "attribs": {"start": V3, "unit_vector": [0, 1, 1]}},
    {"type": "SHAPE", "attribs": {"insert": V3, "size": 2, "name": "S", "rotation": 20, "xscale": 1.5}},
    {"type": "SHAPE", "attribs": {"insert": V3, "size": 2, "name": "S", "xscale": -1, "extrusion": FLIPPED, "thickness": 2}},
    {
        "type": "DIMENSION",
        "attribs": {
            "defpoint": [0, 0, 0],
            "defpoint2": [3, 0, 0],
            "defpoint3": [3, 3, 0],
            "text_midpoint": [1.5, 1, 0],
            "insert": [0, 0, 0],
            "angle": 15,
            "text_rotation": 5,
            "horizontal_direction": 7,
        },
    },
    {"type": "DIMENSION", "attribs": {"defpoint": [1, 1, 0], "defpoint4": [2, 2, 0], "defpoint5": [3, 3, 0], "extrusion": FLIPPED}},
    {"type": "ARC_DIMENSION", "attribs": {"defpoint": [1, 1, 0], "leader_point1": [2, 2, 0], "leader_point2": [3, 4, 0]}},
    {"type": "VIEWPORT", "attribs": {}},
    # test_229c_hatch_transformations
    hatch({}, [H_POLY]),
    hatch({"elevation": [0, 0, 2.5], "extrusion": FLIPPED}, [H_POLY, H_BULGE]),
    hatch({"extrusion": TILTED, "elevation": [0, 0, 1.0]}, [H_EDGE]),
    hatch({}, [H_EDGE, H_BULGE]),
    hatch({"pattern_scale": 2.0, "pattern_angle": 10.0, "solid_fill": 0, "pattern_name": "ANSI31"}, [H_POLY], PATTERN),
    hatch({"extrusion": FLIPPED, "pattern_scale": 1.5}, [H_EDGE], PATTERN),
    hatch({}, [H_POLY], []),
    hatch({}, []),
]


def transform_cases():
    out = []
    for e in ENTITIES:
        dump = dump_entity(build_entity(e))
        for name, m in MATRICES.items():
            out.append(
                {"ty": "transform", "entity": dump, "matrix": mat(m), "name": name}
            )
    return out


@pytest.mark.parametrize("chunk", range(4))
def test_explode_transform_parity(chunk, tmp_path):
    allc = transform_cases()
    cases = [
        dict(c, id=f"t{i}") for i, c in enumerate(allc) if i % 4 == chunk
    ]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="explode_runner")
