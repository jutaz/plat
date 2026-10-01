# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: POLYLINE / LWPOLYLINE virtual_entities, VERTEX attribs/format and
LWPOLYLINE point-array ops (upstream 210_polyline_explode,
210_polyline_vertex_attributes, 220_lwpolyline_2, 220_lwpolyline_explode).
Python is the live oracle; the Rust side is `entity_ops_runner`.
"""
from __future__ import annotations

import json

import pytest

from ezdxf.entities import LWPolyline, Polyline
from ezdxf.entities.polyline import Polymesh
from ezdxf.entities.lwpolyline import compile_array, format_point
from ezdxf.entities.polyline import DXFVertex, vertex_attribs as vertex_attribs_fn
from ezdxf.lldxf import const
from ezdxf.math import Vec3

from ._bridge import assert_parity

SKIP = {"id", "ty"}


def conv(v):
    if isinstance(v, (Vec3,)):
        return [v.x, v.y, v.z]
    if hasattr(v, "x") and hasattr(v, "y"):  # Vec2
        return [v.x, v.y, 0.0]
    return v


def dump(e):
    attribs = {
        k: conv(v)
        for k, v in e.dxf.all_existing_dxf_attribs().items()
        if k not in ("handle", "owner")
    }
    return {"type": e.dxftype(), "attribs": attribs}


def err(exc):
    return {"error": type(exc).__name__}


def make_lw(case):
    lw = LWPolyline.new(dxfattribs=case["attribs"])
    lw.set_points(case["points"])
    return lw


def make_polyline(case):
    pl = Polyline.new(dxfattribs=case["attribs"])
    for v in case["vertices"]:
        pl.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    if pl.is_polygon_mesh:
        return Polymesh.from_polyline(pl)
    return pl


def virtual_lw(case):
    try:
        return {"ok": [dump(e) for e in make_lw(case).virtual_entities()]}
    except Exception as e:
        return err(e)


def virtual_pl(case):
    try:
        return {"ok": [dump(e) for e in make_polyline(case).virtual_entities()]}
    except Exception as e:
        return err(e)


def vertex_attribs(case):
    try:
        a = vertex_attribs_fn(case["data"], case["format"])
        return {"ok": {k: conv(v) for k, v in a.items()}}
    except Exception as e:
        return err(e)


def vertex_format(case):
    try:
        v = DXFVertex.new(dxfattribs=case["attribs"])
        return {"ok": [conv(x) for x in v.format(case["format"])]}
    except Exception as e:
        return err(e)


def append_formatted(case):
    try:
        pl = Polyline.new(dxfattribs=case["attribs"])
        pl.append_formatted_vertices(
            case["points"], case["format"], dxfattribs=case.get("dxfattribs")
        )
        return {"ok": [dump(v) for v in pl.vertices]}
    except Exception as e:
        return err(e)


LW_POINTS = [
    [0, 0, 0, 0, 0],
    [4, 0, 0, 0, 1],
    [4, 4, 0, 0, 0],
    [0, 4, 0, 0, -0.5],
]

LW_CASES = [
    {"ty": "virtual_lwpolyline", "attribs": {}, "points": LW_POINTS},
    {"ty": "virtual_lwpolyline", "attribs": {"flags": 1}, "points": LW_POINTS},
    {
        "ty": "virtual_lwpolyline",
        "attribs": {"flags": 1, "elevation": 3.0, "layer": "L", "color": 2},
        "points": LW_POINTS,
    },
    {
        "ty": "virtual_lwpolyline",
        "attribs": {"extrusion": [0, 0, -1], "elevation": 1.0, "linetype": "DASHED"},
        "points": LW_POINTS,
    },
    {
        "ty": "virtual_lwpolyline",
        "attribs": {"extrusion": [1, 1, 1], "flags": 1},
        "points": LW_POINTS,
    },
    {"ty": "virtual_lwpolyline", "attribs": {}, "points": [[1, 1, 0, 0, 0]]},
    {"ty": "virtual_lwpolyline", "attribs": {"flags": 1}, "points": []},
    {
        "ty": "virtual_lwpolyline",
        "attribs": {"lineweight": 50, "true_color": 0xFF0000},
        "points": [[0, 0, 0, 0, 0.3], [1, 1, 0, 0, 0]],
    },
]

PL_CASES = [
    {
        "ty": "virtual_polyline",
        "attribs": {},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "bulge": 0}},
            {"attribs": {"location": [2, 0, 0], "bulge": 1}},
            {"attribs": {"location": [2, 2, 0]}},
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 1, "elevation": [0, 0, 2.5], "layer": "P"},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "bulge": -0.7}},
            {"attribs": {"location": [2, 0, 0]}},
            {"attribs": {"location": [2, 2, 0], "bulge": 0.2}},
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"extrusion": [0, 0, -1], "color": 3},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "bulge": 0.5}},
            {"attribs": {"location": [2, 1, 0]}},
        ],
    },
    {"ty": "virtual_polyline", "attribs": {}, "vertices": [{"attribs": {"location": [0, 0, 0]}}]},
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 8},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "flags": 32}},
            {"attribs": {"location": [1, 2, 3], "flags": 32}},
            {"attribs": {"location": [4, 5, 6], "flags": 32}},
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 9, "layer": "C"},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "flags": 32}},
            {"attribs": {"location": [1, 2, 3], "flags": 32}},
            {"attribs": {"location": [4, 5, 6], "flags": 32}},
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 16, "m_count": 2, "n_count": 3},
        "vertices": [
            {"attribs": {"location": [x, y, x * y], "flags": 64}}
            for x in range(2)
            for y in range(3)
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 16 | 1 | 32, "m_count": 2, "n_count": 3},
        "vertices": [
            {"attribs": {"location": [x, y, x * y], "flags": 64}}
            for x in range(2)
            for y in range(3)
        ],
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 16, "m_count": 3, "n_count": 3},
        "vertices": [{"attribs": {"location": [0, 0, 0], "flags": 64}}] * 4,
    },
    {
        "ty": "virtual_polyline",
        "attribs": {"flags": 64},
        "vertices": [
            {"attribs": {"location": [0, 0, 0], "flags": 192}},
            {"attribs": {"location": [1, 0, 0], "flags": 192}},
            {"attribs": {"location": [1, 1, 0], "flags": 192}},
            {"attribs": {"location": [0, 1, 0], "flags": 192}},
            {"attribs": {"flags": 128, "vtx0": 1, "vtx1": 2, "vtx2": 3, "vtx3": 4}},
            {"attribs": {"flags": 128, "vtx0": 1, "vtx1": -2, "vtx2": 3, "color": 5}},
            {"attribs": {"flags": 128, "vtx0": -1, "vtx1": -2, "vtx2": 3, "vtx3": -4}},
        ],
    },
]

VA_CASES = [
    {"ty": "vertex_attribs", "data": [1, 2], "format": "xy"},
    {"ty": "vertex_attribs", "data": [1, 2, 3, 4, 0.5], "format": "xyseb"},
    {"ty": "vertex_attribs", "data": [[1, 2, 3], 0.5], "format": "vb"},
    {"ty": "vertex_attribs", "data": [1, 2, 3], "format": "XY"},
    {"ty": "vertex_attribs", "data": [7], "format": "e"},
    {"ty": "vertex_attribs", "data": [1, 2, 9], "format": "xyz"},
    {"ty": "vertex_attribs", "data": [1], "format": "xyseb"},
    {"ty": "vertex_attribs", "data": [], "format": "xy"},
    {"ty": "vertex_attribs", "data": [[1, 2]], "format": "v"},
]

VF_CASES = [
    {"ty": "vertex_format", "attribs": {"location": [1, 2, 3], "bulge": 0.5, "start_width": 1, "end_width": 2}, "format": f}
    for f in ("xyz", "xy", "v", "xyseb", "b", "XYZ", "vbse")
] + [
    {"ty": "vertex_format", "attribs": {"location": [1, 2, 3]}, "format": "xyseb"},
    {"ty": "vertex_format", "attribs": {"location": [1, 2, 3]}, "format": "q"},
]

AF_CASES = [
    {"ty": "append_formatted_vertices", "attribs": {}, "points": [[0, 0], [1, 1]], "format": "xy"},
    {"ty": "append_formatted_vertices", "attribs": {"layer": "A", "linetype": "DASHED"}, "points": [[0, 0, 0.5], [1, 1, 0]], "format": "xyb"},
    {"ty": "append_formatted_vertices", "attribs": {"flags": 8}, "points": [[[0, 0, 0]], [[1, 2, 3]]], "format": "v"},
    {"ty": "append_formatted_vertices", "attribs": {"flags": 16}, "points": [[0, 0, 1]], "format": "xyz", "dxfattribs": {"color": 4, "flags": 2}},
    {"ty": "append_formatted_vertices", "attribs": {"flags": 64}, "points": [[0, 0]], "format": "xy"},
]


def lw_steps(points, steps):
    return {"ty": "lwpoints", "points": points, "steps": steps}


LWP = [[0, 0, 1, 2, 0.5], [1, 1, 0, 0, 0], [2, 0, 3, 4, -1]]

SESSIONS = [
    lw_steps(LWP, [{"op": "len"}, {"op": "points"}, {"op": "vertices"}]),
    lw_steps(LWP, [{"op": "get", "index": 0}, {"op": "get", "index": -1}, {"op": "get", "index": 3}, {"op": "get", "index": -4}]),
    lw_steps(LWP, [{"op": "slice", "slice": [0, 2, 1]}, {"op": "slice", "slice": [None, None, -1]}, {"op": "slice", "slice": [1, None, 1]}, {"op": "slice", "slice": [-2, None, 1]}, {"op": "slice", "slice": [0, 3, 2]}]),
    lw_steps(LWP, [{"op": "set", "index": 1, "point": [9, 9]}, {"op": "points"}, {"op": "set", "index": 7, "point": [1, 1]}, {"op": "set", "index": -1, "point": [5, 6, 7, 8, 9]}, {"op": "points"}]),
    lw_steps(LWP, [{"op": "insert", "pos": 1, "point": [7, 7]}, {"op": "insert", "pos": -1, "point": [8, 8, 0.5], "format": "xyb"}, {"op": "insert", "pos": 99, "point": [1, 1]}, {"op": "insert", "pos": -99, "point": [2, 2]}, {"op": "points"}]),
    lw_steps(LWP, [{"op": "del", "index": 0}, {"op": "points"}, {"op": "del", "index": 99}, {"op": "del", "slice": [0, 1, 1]}, {"op": "points"}]),
    lw_steps(LWP, [{"op": "append", "point": [5, 5]}, {"op": "append", "point": [6, 6, 0.1], "format": "xyb"}, {"op": "append_points", "points": [[1, 2], [3, 4]], "format": "xy"}, {"op": "points"}, {"op": "clear"}, {"op": "len"}]),
    lw_steps(LWP, [{"op": "set_points", "points": [[1, 2, 3, 4, 5]], "format": "xyseb"}, {"op": "points"}, {"op": "get_points", "format": "xy"}, {"op": "get_points", "format": "vb"}, {"op": "get_points", "format": "xyseb"}]),
    lw_steps([], [{"op": "len"}, {"op": "get", "index": 0}, {"op": "get_points"}, {"op": "vertices"}]),
    lw_steps(LWP, [{"op": "format_point", "point": [1, 2, 3, 4, 5], "format": "xyseb"}, {"op": "format_point", "point": [1, 2, 3, 4, 5], "format": "vb"}, {"op": "format_point", "point": [1, 2], "format": "e"}]),
    lw_steps(LWP, [{"op": "compile_array", "point": [1, 2], "format": "xy"}, {"op": "compile_array", "point": [[1, 2, 3], 0.5], "format": "vb"}, {"op": "compile_array", "point": [1, 2, 3], "format": "xyz"}, {"op": "compile_array", "point": [1], "format": "xy"}]),
]


def lw_session(case):
    lw = LWPolyline.new()
    lw.set_points(case["points"])
    out = []
    for s in case["steps"]:
        op = s["op"]
        try:
            if op == "len":
                r = len(lw)
            elif op == "points":
                r = [list(p) for p in lw.lwpoints]
            elif op == "get":
                r = list(lw[s["index"]])
            elif op == "slice":
                r = [list(p) for p in lw[slice(*s["slice"])]]
            elif op == "set":
                lw[s["index"]] = s["point"]
                r = None
            elif op == "insert":
                lw.insert(s["pos"], s["point"], s.get("format", "xyseb"))
                r = None
            elif op == "del":
                if "slice" in s:
                    del lw[slice(*s["slice"])]
                else:
                    del lw[s["index"]]
                r = None
            elif op == "append":
                lw.append(s["point"], s.get("format", "xyseb"))
                r = None
            elif op == "append_points":
                lw.append_points(s["points"], s.get("format", "xyseb"))
                r = None
            elif op == "set_points":
                lw.set_points(s["points"], s.get("format", "xyseb"))
                r = None
            elif op == "clear":
                lw.clear()
                r = None
            elif op == "get_points":
                r = [list(map(conv, p)) for p in lw.get_points(s.get("format", "xyseb"))]
            elif op == "vertices":
                r = [list(v) for v in lw.vertices()]
            elif op == "format_point":
                r = list(
                    map(conv, format_point(compile_array(s["point"]), s.get("format", "xyseb")))
                )
            elif op == "compile_array":
                r = list(compile_array(s["point"], s.get("format", "xyseb")))
            else:
                raise ValueError(op)
            out.append({"ok": r})
        except Exception as e:
            out.append(err(e))
    return {"ok": out}


def expected(case):
    fn = {
        "virtual_lwpolyline": virtual_lw,
        "virtual_polyline": virtual_pl,
        "vertex_attribs": vertex_attribs,
        "vertex_format": vertex_format,
        "append_formatted_vertices": append_formatted,
        "lwpoints": lw_session,
    }[case["ty"]]
    return json.loads(json.dumps(fn(case)))


def _with_ids(cases, prefix):
    return [dict(c, id=f"{prefix}{i}") for i, c in enumerate(cases)]


@pytest.mark.parametrize(
    "name,cases",
    [
        ("lwv", LW_CASES),
        ("plv", PL_CASES),
        ("va", VA_CASES),
        ("vf", VF_CASES),
        ("af", AF_CASES),
        ("lws", SESSIONS),
    ],
)
def test_entity_ops_polyline(name, cases, tmp_path):
    assert_parity(
        _with_ids(cases, name),
        expected,
        tmp_path,
        pkg="dxf-entity",
        bin="entity_ops_runner",
    )
