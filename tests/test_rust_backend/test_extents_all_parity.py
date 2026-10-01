# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ezdxf.bbox (extents / multi_flat / multi_recursive), ezdxf.disassemble
(make_primitive, to_vertices, to_control_vertices, to_paths, recursive_decompose)
and ezdxf.path.make_path for LINE, POINT, CIRCLE, ARC, ELLIPSE, LWPOLYLINE,
POLYLINE, SPLINE (control points), SOLID, TRACE, 3DFACE and INSERT/MINSERT with
explicit block content (upstream test_416a, test_416b, test_417).
Python is the live oracle; the Rust side is `extents_runner`.

Not covered (see report): TEXT/MTEXT (system TrueType metrics), wide
LWPOLYLINE/POLYLINE and polyface (TraceBuilder/MeshVertexMerger), fit-point
SPLINE, cache tests, anything that needs a loaded Drawing.
"""
from __future__ import annotations

import ezdxf
import pytest
from ezdxf import bbox, disassemble
from ezdxf.entities import factory
from ezdxf.entities.polyline import DXFVertex
from ezdxf.math import Vec3
from ezdxf.path import make_path

from ._bridge import assert_parity


def v3(p):
    p = Vec3(p)
    return [p.x, p.y, p.z]


def benc(b):
    return [v3(b.extmin), v3(b.extmax)] if b.has_data else None


def penc(path):
    cmds = []
    for e in path.commands():
        t = int(e.type)
        if t in (1, 4):
            cmds.append([t, v3(e.end)])
        elif t == 2:
            cmds.append([t, v3(e.end), v3(e.ctrl)])
        else:
            cmds.append([t, v3(e.end), v3(e.ctrl1), v3(e.ctrl2)])
    return {"start": v3(path.start), "commands": cmds}


def build(spec, doc):
    e = factory.new(spec["type"], dxfattribs=spec.get("attribs", {}), doc=doc)
    t = spec["type"]
    if t == "LWPOLYLINE":
        e.set_points(spec["points"])
    elif t == "POLYLINE":
        for v in spec["vertices"]:
            e.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    elif t == "SPLINE":
        e.control_points = spec.get("control_points", [])
        if "knots" in spec:
            e.knots = spec["knots"]
        if "weights" in spec:
            e.weights = spec["weights"]
    return e


def build_all(case):
    blocks = case.get("blocks")
    doc = None
    if blocks:
        doc = ezdxf.new()
        for name, b in blocks.items():
            blk = doc.blocks.new(name, base_point=b["base_point"])
            for s in b["entities"]:
                blk.add_entity(build(s, doc))
    return [build(s, doc) for s in case["entities"]]


def dump(e):
    t, d = e.dxftype(), e.dxf
    if t == "LINE":
        return {"t": t, "start": v3(d.start), "end": v3(d.end)}
    if t == "POINT":
        return {"t": t, "location": v3(d.location)}
    if t in ("CIRCLE", "ARC"):
        r = {"t": t, "center": v3(d.center), "radius": d.radius, "extrusion": v3(d.extrusion)}
        if t == "ARC":
            r.update(start_angle=d.start_angle, end_angle=d.end_angle)
        return r
    if t == "ELLIPSE":
        return {
            "t": t,
            "center": v3(d.center),
            "major_axis": v3(d.major_axis),
            "extrusion": v3(d.extrusion),
            "ratio": d.ratio,
            "start_param": d.start_param,
            "end_param": d.end_param,
        }
    if t == "LWPOLYLINE":
        return {
            "t": t,
            "points": [[x, y, b] for x, y, s, en, b in e.lwpoints],
            "elevation": d.elevation,
            "extrusion": v3(d.extrusion),
            "closed": bool(e.closed),
        }
    if t == "POLYLINE":
        return {
            "t": t,
            "points": [[*v3(v.dxf.location), v.dxf.bulge] for v in e.vertices],
            "elevation": v3(d.elevation) if d.hasattr("elevation") else None,
            "extrusion": v3(d.extrusion),
            "closed": bool(e.is_closed),
        }
    if t == "SPLINE":
        return {
            "t": t,
            "degree": d.degree,
            "control_points": [v3(p) for p in e.control_points],
            "knots": list(e.knots),
            "weights": list(e.weights),
        }
    if t in ("SOLID", "TRACE", "3DFACE"):
        r = {"t": t, **{f"vtx{i}": v3(d.get(f"vtx{i}", Vec3())) for i in range(4)}}
        if t == "3DFACE":
            r["has_vtx3"] = d.get("vtx3") is not None
        else:
            r["extrusion"] = v3(d.extrusion)
        return r
    return {"t": t}


def expected(case):
    try:
        ents = build_all(case)
        ty = case["ty"]
        fast = case.get("fast", False)
        if ty == "extents":
            return {"ok": benc(bbox.extents(ents, fast=fast))}
        if ty == "multi_flat":
            return {"ok": [benc(b) for b in bbox.multi_flat(ents, fast=fast)]}
        if ty == "multi_recursive":
            return {"ok": [benc(b) for b in bbox.multi_recursive(ents, fast=fast)]}
        if ty == "recursive_decompose":
            return {"ok": [dump(e) for e in disassemble.recursive_decompose(ents)]}
        if ty == "make_path":
            return {"ok": penc(make_path(ents[0]))}
        prims = disassemble.to_primitives(ents)
        if ty == "to_vertices":
            return {"ok": [v3(p) for p in disassemble.to_vertices(prims)]}
        if ty == "to_control_vertices":
            return {"ok": [v3(p) for p in disassemble.to_control_vertices(prims)]}
        if ty == "to_paths":
            return {"ok": [penc(p) for p in disassemble.to_paths(prims)]}
        if ty == "primitive":
            p = disassemble.make_primitive(ents[0])
            return {
                "ok": {
                    "empty": p.is_empty,
                    "path": penc(p.path) if p.path is not None else None,
                    "vertices": [v3(x) for x in p.vertices()],
                    "bbox_fast": benc(p.bbox(True)),
                    "bbox": benc(p.bbox(False)),
                }
            }
        raise AssertionError(ty)
    except Exception as exc:
        return {"error": type(exc).__name__}


def ent(t, attribs=None, **kw):
    return {"type": t, "attribs": attribs or {}, **kw}


LW_PTS = [[0, 0, 0, 0, 0], [4, 0, 0, 0, 1], [4, 4, 0, 0, 0], [0, 4, 0, 0, -0.5]]


def vtx(loc, bulge=None, **kw):
    a = {"location": loc, **kw}
    if bulge is not None:
        a["bulge"] = bulge
    return {"attribs": a}


SIMPLE = {
    "line": ent("LINE", {"start": [0, 0, 0], "end": [3, 4, 5]}),
    "point": ent("POINT", {"location": [1, 2, 3]}),
    "circle": ent("CIRCLE", {"center": [1, 2, 0], "radius": 2}),
    "circle_neg_ext": ent("CIRCLE", {"center": [1, 2, 3], "radius": 2.5, "extrusion": [0, 0, -1]}),
    "circle_ext": ent("CIRCLE", {"center": [1, 2, 3], "radius": 1.5, "extrusion": [1, 1, 1]}),
    "circle_zero": ent("CIRCLE", {"center": [1, 2, 0], "radius": 0}),
    "circle_negr": ent("CIRCLE", {"center": [0, 0, 0], "radius": -3}),
    "arc": ent("ARC", {"center": [1, 2, 0], "radius": 3, "start_angle": 30, "end_angle": 120}),
    "arc_wrap": ent("ARC", {"center": [0, 0, 1], "radius": 3, "start_angle": 300, "end_angle": 60}),
    "arc_ext": ent(
        "ARC",
        {"center": [1, 2, 3], "radius": 2, "start_angle": 10, "end_angle": 200, "extrusion": [0, 1, 1]},
    ),
    "arc_full": ent("ARC", {"center": [0, 0, 0], "radius": 2, "start_angle": 0, "end_angle": 360}),
    "ellipse": ent("ELLIPSE", {"center": [1, 1, 0], "major_axis": [3, 1, 0], "ratio": 0.5}),
    "ellipse_part": ent(
        "ELLIPSE",
        {"center": [1, 1, 0], "major_axis": [3, 1, 0], "ratio": 0.4, "start_param": 0.5, "end_param": 4.0},
    ),
    "ellipse_ext": ent(
        "ELLIPSE",
        {
            "center": [0, 1, 2],
            "major_axis": [0, 2, 0],
            "extrusion": [0, 0, -1],
            "ratio": 0.3,
            "start_param": 1.0,
            "end_param": 5.0,
        },
    ),
    "lw": ent("LWPOLYLINE", {}, points=LW_PTS),
    "lw_closed": ent("LWPOLYLINE", {"flags": 1}, points=LW_PTS),
    "lw_elev_ext": ent(
        "LWPOLYLINE", {"flags": 1, "elevation": 3.0, "extrusion": [0, 0, -1]}, points=LW_PTS
    ),
    "lw_ext": ent("LWPOLYLINE", {"extrusion": [1, 1, 1], "elevation": 1.0}, points=LW_PTS),
    "lw_empty": ent("LWPOLYLINE", {}, points=[]),
    "lw_one": ent("LWPOLYLINE", {}, points=[[1, 1, 0, 0, 0]]),
    "lw_tiny_bulge": ent("LWPOLYLINE", {}, points=[[0, 0, 0, 0, 1e-7], [2, 0, 0, 0, 0]]),
    "pl2d": ent(
        "POLYLINE",
        {"flags": 0},
        vertices=[vtx([0, 0, 0], 0.5), vtx([4, 0, 0]), vtx([4, 3, 0], -1), vtx([0, 3, 0])],
    ),
    "pl2d_closed_elev": ent(
        "POLYLINE",
        {"flags": 1, "elevation": [0, 0, 2], "extrusion": [0, 0, -1]},
        vertices=[vtx([0, 0, 2], 0.5), vtx([4, 0, 2]), vtx([4, 3, 2], 0.25)],
    ),
    "pl2d_no_elev": ent(
        "POLYLINE",
        {"flags": 0, "extrusion": [1, 1, 1]},
        vertices=[vtx([0, 0, 5]), vtx([4, 0, 5]), vtx([4, 3, 5])],
    ),
    "pl2d_empty": ent("POLYLINE", {"flags": 0}, vertices=[]),
    "pl3d": ent(
        "POLYLINE",
        {"flags": 8},
        vertices=[vtx([0, 0, 0], flags=32), vtx([4, 0, 1], flags=32), vtx([4, 3, 2], flags=32)],
    ),
    "pl3d_closed": ent(
        "POLYLINE",
        {"flags": 9},
        vertices=[vtx([0, 0, 0], flags=32), vtx([4, 0, 1], flags=32), vtx([4, 3, 2], flags=32)],
    ),
    "polymesh": ent("POLYLINE", {"flags": 16}, vertices=[vtx([0, 0, 0], flags=64)]),
    "spline": ent(
        "SPLINE",
        {"degree": 3},
        control_points=[[0, 0, 0], [1, 2, 0], [3, 3, 1], [5, 1, 0], [6, 0, 0]],
        knots=[0, 0, 0, 0, 0.5, 1, 1, 1, 1],
    ),
    "spline_noknots": ent(
        "SPLINE", {"degree": 3}, control_points=[[0, 0, 0], [1, 2, 0], [3, 3, 1], [5, 1, 0]]
    ),
    "spline_rational": ent(
        "SPLINE",
        {"degree": 2},
        control_points=[[0, 0, 0], [1, 2, 0], [3, 3, 0], [5, 0, 0]],
        knots=[0, 0, 0, 0.5, 1, 1, 1],
        weights=[1, 2, 1, 1],
    ),
    "spline_deg4": ent(
        "SPLINE",
        {"degree": 4},
        control_points=[[0, 0, 0], [1, 2, 0], [3, 3, 0], [5, 0, 0], [6, 2, 0], [8, 0, 0]],
        knots=[0, 0, 0, 0, 0, 0.4, 1, 1, 1, 1, 1],
    ),
    "spline_empty": ent("SPLINE", {"degree": 3}),
    "solid": ent(
        "SOLID",
        {"vtx0": [0, 0, 0], "vtx1": [2, 0, 0], "vtx2": [0, 2, 0], "vtx3": [2, 2, 0]},
    ),
    "solid_tri": ent(
        "SOLID",
        {"vtx0": [0, 0, 0], "vtx1": [2, 0, 0], "vtx2": [0, 2, 0], "vtx3": [0, 2, 0]},
    ),
    "solid_no_vtx3": ent(
        "SOLID", {"vtx0": [1, 1, 0], "vtx1": [2, 1, 0], "vtx2": [1, 2, 0]}
    ),
    "solid_ext": ent(
        "SOLID",
        {
            "vtx0": [0, 0, 1],
            "vtx1": [2, 0, 1],
            "vtx2": [0, 2, 1],
            "vtx3": [2, 2, 1],
            "extrusion": [0, 0, -1],
        },
    ),
    "trace": ent(
        "TRACE",
        {"vtx0": [0, 0, 0], "vtx1": [2, 0, 0], "vtx2": [0, 2, 0], "vtx3": [2, 3, 0], "extrusion": [1, 1, 1]},
    ),
    "face": ent(
        "3DFACE",
        {"vtx0": [0, 0, 0], "vtx1": [2, 0, 1], "vtx2": [0, 2, 2], "vtx3": [2, 2, 3]},
    ),
    "face_tri": ent(
        "3DFACE",
        {"vtx0": [0, 0, 0], "vtx1": [2, 0, 1], "vtx2": [0, 2, 2], "vtx3": [0, 2, 2]},
    ),
    "face_no_vtx3": ent("3DFACE", {"vtx0": [0, 0, 0], "vtx1": [2, 0, 1], "vtx2": [0, 2, 2]}),
    "unknown": ent("RAY"),
}

BLOCK_A = {
    "base_point": [1, 2, 3],
    "entities": [
        SIMPLE["line"],
        SIMPLE["point"],
        SIMPLE["circle"],
        SIMPLE["arc"],
        SIMPLE["ellipse_part"],
        SIMPLE["lw"],
        SIMPLE["pl2d"],
        SIMPLE["pl3d"],
        SIMPLE["spline"],
        SIMPLE["solid"],
        SIMPLE["trace"],
        SIMPLE["face"],
        SIMPLE["face_no_vtx3"],
    ],
}
BLOCK_B = {
    "base_point": [0, 0, 0],
    "entities": [
        ent("INSERT", {"name": "A", "insert": [5, 0, 0], "rotation": 20, "xscale": 0.5, "yscale": 0.5}),
        SIMPLE["circle_ext"],
    ],
}
BLOCK_C = {
    "base_point": [0, 0, 0],
    "entities": [
        ent("INSERT", {"name": "A", "insert": [1, 1, 0], "rotation": 30}),
        SIMPLE["arc_ext"],
        SIMPLE["lw_ext"],
    ],
}
BLOCKS = {"A": BLOCK_A, "B": BLOCK_B, "C": BLOCK_C}


def ins(name, **attribs):
    return ent("INSERT", {"name": name, "insert": [10, 0, 0], **attribs})


INSERTS = {
    "plain": ins("A"),
    "rot_scale": ins("A", rotation=30, xscale=2, yscale=2, zscale=2),
    "nonuniform": ins("A", xscale=2, yscale=3, zscale=1),
    "nonuniform_rot": ins("A", xscale=2, yscale=-3, zscale=1.5, rotation=40),
    "mirror_x": ins("A", xscale=-1),
    "ext_neg": ins("A", extrusion=[0, 0, -1], rotation=15),
    "ext_diag": ins("A", extrusion=[1, 1, 1], rotation=15, xscale=1.5, yscale=1.5, zscale=1.5),
    "minsert": ins("A", row_count=2, column_count=3, row_spacing=7, column_spacing=9, rotation=25),
    "minsert_dedupe": ins("A", row_count=2, column_count=2, row_spacing=7, column_spacing=0),
    "nested_b": ins("B", rotation=10),
    "nested_b_nonuniform": ins("B", xscale=2, yscale=1, rotation=0),
    "nested_c_nonuniform": ins("C", xscale=2, yscale=1),
    "nested_c_uniform": ins("C", xscale=2, yscale=2, zscale=2, rotation=15),
    "missing": ins("NOPE"),
}


def cases_for(ty, entity_lists, **extra):
    out = []
    for key, ents in entity_lists.items():
        c = {"id": f"{ty}:{key}", "ty": ty, "entities": ents, **extra}
        if any(e["type"] == "INSERT" for e in ents):
            c["blocks"] = BLOCKS
        out.append(c)
    return out


SINGLES = {k: [v] for k, v in SIMPLE.items()}
INSERT_SINGLES = {f"ins_{k}": [v] for k, v in INSERTS.items()}
COMBOS = {
    "mixed": [SIMPLE["line"], SIMPLE["circle"], SIMPLE["lw"], SIMPLE["unknown"], SIMPLE["spline"]],
    "empty": [],
    "point_only": [SIMPLE["point"]],
    "two_inserts": [INSERTS["plain"], INSERTS["rot_scale"], SIMPLE["arc"]],
}


def run(tmp_path, cases):
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="extents_runner")


@pytest.mark.parametrize("fast", [False, True])
@pytest.mark.parametrize("ty", ["extents", "multi_flat", "multi_recursive"])
def test_bbox(tmp_path, ty, fast):
    lists = {**SINGLES, **INSERT_SINGLES, **COMBOS}
    run(tmp_path, cases_for(ty, lists, fast=fast))


@pytest.mark.parametrize("ty", ["primitive"])
def test_make_primitive(tmp_path, ty):
    run(tmp_path, cases_for(ty, SINGLES))


@pytest.mark.parametrize("ty", ["to_vertices", "to_control_vertices", "to_paths"])
def test_disassemble_streams(tmp_path, ty):
    run(tmp_path, cases_for(ty, {**SINGLES, **INSERT_SINGLES, **COMBOS}))


def test_recursive_decompose(tmp_path):
    run(tmp_path, cases_for("recursive_decompose", {**SINGLES, **INSERT_SINGLES, **COMBOS}))


def test_make_path(tmp_path):
    run(tmp_path, cases_for("make_path", {**SINGLES, **INSERT_SINGLES}))
