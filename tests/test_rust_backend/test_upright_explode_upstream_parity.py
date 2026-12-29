import json
import math

import pytest

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import (
    err,
    upright_cases as base_upright_cases,
    virtual_cases as base_virtual_cases,
    f_upright as base_f_upright,
    f_virtual as base_f_virtual,
    build_entity as base_build_entity,
    dump_entity as base_dump_entity,
    build_hatch as base_build_hatch,
    dump_hatch as base_dump_hatch,
)
from .test_explode_insert_parity import (
    build_world as ei_build_world,
    dumps as ei_dumps,
    f_virtual as ei_f_virtual,
    f_explode as ei_f_explode,
    expected as ei_expected,
    ent as ei_ent,
    insert as ei_insert,
    block as ei_block,
    norm as ei_norm,
)

FLIPPED = [0, 0, -1]
CLASSES_EXTRA = {}


def conv(v):
    from ezdxf.math import Vec2, Vec3
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, Vec2):
        return [v.x, v.y, 0.0]
    return v


def attribs_of(e, skip=("handle", "owner")):
    return {k: conv(v) for k, v in e.dxf.all_existing_dxf_attribs().items() if k not in skip}


def dump_pattern(h):
    if h.pattern is None:
        return None
    out = []
    for line in h.pattern.lines:
        out.append([
            float(line.angle),
            [float(line.base_point.x), float(line.base_point.y)],
            [float(line.offset.x), float(line.offset.y)],
            [float(x) for x in line.dash_length_items],
        ])
    return out


def dump_gradient(h):
    if h.gradient is None:
        return None
    return {"rotation": h.gradient.rotation}


def build_hatch(attribs, paths, pattern=None, gradient=None, seeds=None, pattern_angle=None, offset_vector=None):
    from .test_entity_ops_upright_parity import build_hatch as bh, build_edge_path
    a = dict(attribs)
    a.pop("offset_vector", None)
    h = bh(a, paths)
    if pattern is not None:
        from ezdxf.entities.pattern import Pattern, PatternLine
        p = Pattern()
        for line in pattern:
            if isinstance(line, dict):
                p.lines.append(PatternLine(line["angle"], line["base_point"], line["offset"], line["dashes"]))
            else:
                p.lines.append(PatternLine(line[0], line[1], line[2], line[3]))
        h.pattern = p
    if gradient is not None:
        from ezdxf.entities.gradient import Gradient
        g = Gradient()
        g.rotation = gradient.get("rotation", 0.0)
        h.gradient = g
    if seeds is not None:
        h.seeds = [tuple(s) for s in seeds]
    if pattern_angle is not None:
        h.dxf.pattern_angle = pattern_angle
    if offset_vector is not None:
        h.dxf.offset_vector = offset_vector
    return h


def dump_hatch(h):
    from .test_entity_ops_upright_parity import dump_hatch as dh
    base = dh(h)
    out = {"type": "HATCH", "attribs": attribs_of(h), "paths": base}
    if h.pattern is not None:
        out["pattern"] = dump_pattern(h)
    if h.gradient is not None:
        out["gradient"] = dump_gradient(h)
    if h.seeds:
        out["seeds"] = [[float(s[0]), float(s[1])] for s in h.seeds]
    # pattern_angle / offset_vector live in attribs already via attribs_of
    return out


def build_entity(d):
    from ezdxf.entities import MPolygon
    ty = d["type"]
    if ty == "MPOLYGON":
        h = build_hatch(d["attribs"], d["paths"],
                        pattern=d.get("pattern"), gradient=d.get("gradient"),
                        seeds=d.get("seeds"), pattern_angle=d.get("pattern_angle"),
                        offset_vector=d.get("offset_vector"))
        # convert hatch to mpolygon by reusing attribs; build as Hatch then change type impossible, so build MPolygon manually
        m = MPolygon.new(dxfattribs=d["attribs"])
        m.paths = h.paths
        m.pattern = h.pattern
        m.gradient = h.gradient
        m.seeds = h.seeds
        if "pattern_angle" in (d.get("attribs") or {}):
            m.dxf.pattern_angle = d["attribs"]["pattern_angle"]
        if "offset_vector" in (d.get("attribs") or {}):
            m.dxf.offset_vector = d["attribs"]["offset_vector"]
        return m
    if ty == "HATCH":
        return build_hatch(d["attribs"], d["paths"],
                           pattern=d.get("pattern"), gradient=d.get("gradient"),
                           seeds=d.get("seeds"), pattern_angle=d.get("pattern_angle"),
                           offset_vector=d.get("offset_vector"))
    # fall back to base for others
    e = base_build_entity(d)
    return e


def dump_entity(e):
    ty = e.dxftype()
    if ty in ("HATCH", "MPOLYGON"):
        out = dump_hatch(e) if ty == "HATCH" else None
        if ty == "MPOLYGON":
            out = {"type": "MPOLYGON", "attribs": attribs_of(e), "paths": base_dump_hatch(e) if False else None}
            # reuse dump_hatch logic by treating as hatch-like
            from .test_entity_ops_upright_parity import dump_hatch as dh
            out["paths"] = dh(e)
            if e.pattern is not None:
                out["pattern"] = dump_pattern(e)
            if e.gradient is not None:
                out["gradient"] = dump_gradient(e)
            if e.seeds:
                out["seeds"] = [[float(s[0]), float(s[1])] for s in e.seeds]
        return out
    return base_dump_entity(e)


# Need base_dump_hatch accessible
from .test_entity_ops_upright_parity import dump_hatch as base_dump_hatch

# fix dump_entity hatch paths use base_dump_hatch already; above references ok
def dump_entity2(e):
    ty = e.dxftype()
    if ty in ("HATCH", "MPOLYGON"):
        from .test_entity_ops_upright_parity import dump_hatch as dh
        at = attribs_of(e)
        if "offset_vector" in at and isinstance(at["offset_vector"], list):
            at["offset_vector"] = [float(at["offset_vector"][0]), float(at["offset_vector"][1])]
        out = {"type": ty, "attribs": at, "paths": dh(e)}
        if e.pattern is not None:
            out["pattern"] = dump_pattern(e)
        if e.gradient is not None:
            out["gradient"] = dump_gradient(e)
        if e.seeds:
            out["seeds"] = [[float(s[0]), float(s[1])] for s in e.seeds]
        return out
    return base_dump_entity(e)

dump_entity = dump_entity2


def f_upright(case):
    try:
        e = build_entity(case["entity"])
        upright(e) if False else None
        from ezdxf.upright import upright as up
        up(e)
        return {"ok": dump_entity(e)}
    except Exception as ex:
        return err(ex)


def f_virtual(case):
    try:
        h = build_hatch(case["attribs"], case["paths"],
                        pattern=case.get("pattern"), gradient=case.get("gradient"),
                        seeds=case.get("seeds"), pattern_angle=case.get("pattern_angle"),
                        offset_vector=case.get("offset_vector"))
        # but build_hatch signature uses paths; case has paths
        from ezdxf.explode import virtual_boundary_path_entities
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
        out["knots"] = [float(k) for k in e.knots]
        out["control_points"] = [conv(__import__("ezdxf").math.Vec3(v)) for v in e.control_points]
        out["weights"] = [float(w) for w in e.weights]
        out["fit_points"] = [conv(__import__("ezdxf").math.Vec3(v)) for v in e.fit_points]
    return out


# upright cases: start from base, plus extras
def extra_upright():
    out = []
    FLIPPED = [0, 0, -1]
    # z variations for types
    for ty in ("CIRCLE", "ARC", "SOLID", "TRACE", "INSERT", "LWPOLYLINE", "POLYLINE"):
        for ext in ([0, 0, -1],):
            for el in (2.0,):
                if ty == "CIRCLE":
                    e = {"type": "CIRCLE", "attribs": {"center": [1, 2, 3], "radius": 2, "extrusion": ext, "elevation": el}}
                elif ty == "ARC":
                    e = {"type": "ARC", "attribs": {"center": [1, 2, 3], "radius": 2, "start_angle": 30, "end_angle": 100, "extrusion": ext, "elevation": el}}
                elif ty == "SOLID":
                    e = {"type": "SOLID", "attribs": {"vtx0": [1, 2, 3], "vtx1": [4, 5, 6], "vtx3": [7, 8, 9], "extrusion": ext, "elevation": el}}
                elif ty == "TRACE":
                    e = {"type": "TRACE", "attribs": {"vtx0": [1, 2, 3], "vtx2": [4, 5, 6], "extrusion": ext, "elevation": el}}
                elif ty == "INSERT":
                    e = {"type": "INSERT", "attribs": {"name": "B", "insert": [1, 2, 3], "extrusion": ext, "elevation": el}}
                elif ty == "LWPOLYLINE":
                    e = {"type": "LWPOLYLINE", "attribs": {"extrusion": ext, "elevation": el}, "points": [[0, 0, 0, 0, 0]]}
                else:
                    e = {"type": "POLYLINE", "attribs": {"extrusion": ext, "elevation": [0, 0, el]}, "vertices": [{"attribs": {"location": [1, 2, 0]}}]}
                out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # INSERT grid (2 cases)
    for xs in (2, 3):
        e = {"type": "INSERT", "attribs": {"name": "B", "insert": [1, 2, 3], "rotation": 30, "xscale": xs, "zscale": 3, "column_spacing": 5.0, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "extrusion": FLIPPED}}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # ELLIPSE z
    e = {"type": "ELLIPSE", "attribs": {"center": [1, 2, 3], "major_axis": [2, 0, 0], "ratio": 0.5, "extrusion": FLIPPED}}
    out.append({"ty": "upright", "entity": dump_entity(build_entity(e))})
    # HATCH/MPOLYGON with pattern/gradient/seeds
    for ty in ("HATCH", "MPOLYGON"):
        # pattern
        ent = {"type": ty, "attribs": {"extrusion": FLIPPED}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}],
               "pattern": [{"angle": 30, "base_point": [0, 0], "offset": [1, 1], "dashes": [1.0, -0.5]}]}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
        # gradient
        ent = {"type": ty, "attribs": {"extrusion": FLIPPED}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}],
               "gradient": {"rotation": 45.0}}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
        # seeds
        ent = {"type": ty, "attribs": {"extrusion": FLIPPED}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}],
               "seeds": [[0.5, 0.5]]}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
        # z
        ent = {"type": ty, "attribs": {"extrusion": FLIPPED, "elevation": [0, 0, 2.0]}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}]}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    # MPOLYGON offset_vector (2 cases)
    for ov in ([[1, 2], [3, 4]]):
        ent = {"type": "MPOLYGON", "attribs": {"extrusion": FLIPPED, "offset_vector": ov}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}]}
        out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    # pattern_angle without pattern
    ent = {"type": "HATCH", "attribs": {"extrusion": FLIPPED, "pattern_angle": 30.0}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}]}
    out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    # pattern without pattern_angle
    ent = {"type": "HATCH", "attribs": {"extrusion": FLIPPED}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]]}],
           "pattern": [{"angle": 10, "base_point": [0, 0], "offset": [1, 0], "dashes": []}]}
    out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    # HATCH with ellipse edges covering required starts
    for start in (0, 30, 350):
        for ccw in (True, False):
            ent = {"type": "HATCH", "attribs": {"extrusion": FLIPPED}, "paths": [
                {"type": "edge", "edges": [
                    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
                     "start_angle": start, "end_angle": start + 10, "ccw": ccw}]}]}
            out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    for ccw in (True, False):
        for end in (360, 360 - 1e-12):
            ent = {"type": "HATCH", "attribs": {"extrusion": FLIPPED}, "paths": [
                {"type": "edge", "edges": [
                    {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
                     "start_angle": 0, "end_angle": end, "ccw": ccw}]}]}
            out.append({"ty": "upright", "entity": dump_entity(build_entity(ent))})
    # block missing case handled in block section
    return out


def all_upright():
    return base_upright_cases() + extra_upright()


# virtual cases: base + extra covering ellipse edges and all boundary kinds
def extra_virtual():
    out = []
    # ellipse edges
    for start in (0, 30, 350):
        for ccw in (True, False):
            paths = [{"type": "edge", "edges": [
                {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
                 "start_angle": start, "end_angle": start + 10, "ccw": ccw}]}]
            out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": [0, 0, 1], "elevation": [0, 0, 0]}, "paths": paths})
    for ccw in (True, False):
        # full
        paths = [{"type": "edge", "edges": [
            {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
             "start_angle": 0, "end_angle": 360, "ccw": ccw}]}]
        out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": [0, 0, 1], "elevation": [0, 0, 0]}, "paths": paths})
        # almost full
        paths = [{"type": "edge", "edges": [
            {"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5,
             "start_angle": 0, "end_angle": 360 - 1e-12, "ccw": ccw}]}]
        out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": [0, 0, 1], "elevation": [0, 0, 0]}, "paths": paths})
    # boundary all tilt/elevation for line, arc, spline, polyline, ellipse
    for extr in ([0, 0, 1], [0, 0, -1], [1, 1, 1]):
        for elev in (0.0, 2.0):
            for kind in ("line", "arc", "spline"):
                if kind == "line":
                    edges = [{"type": "line", "start": [0, 0], "end": [1, 2]}]
                elif kind == "arc":
                    edges = [{"type": "arc", "center": [1, 1], "radius": 2, "start_angle": 10, "end_angle": 120, "ccw": True}]
                else:
                    edges = [{"type": "spline", "control_points": [[0, 0], [1, 2], [2, 0], [3, 3]], "knot_values": [0, 0, 0, 0, 1, 1, 1, 1], "degree": 3}]
                paths = [{"type": "edge", "edges": edges}]
                out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": extr, "elevation": [0, 0, elev]}, "paths": paths})
            # ellipse
            paths = [{"type": "edge", "edges": [{"type": "ellipse", "center": [1, 1], "major_axis": [2, 1], "ratio": 0.5, "start_angle": 0, "end_angle": 360, "ccw": True}]}]
            out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": extr, "elevation": [0, 0, elev]}, "paths": paths})
            # polyline
            out.append({"ty": "virtual_boundary_paths", "attribs": {"extrusion": extr, "elevation": [0, 0, elev]}, "paths": [{"type": "polyline", "vertices": [[0, 0, 0], [1, 0, 0], [1, 1, 0]], "closed": True}]})
    # z elevation flat case for polyline -z handled above
    return out


def all_virtual():
    return base_virtual_cases() + extra_virtual()


# block cases
def block_cases():
    out = []
    def add(ty, case):
        out.append(case)
    # missing block
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("NOPE"), "blocks": {"B": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}})
    # helper to make block case
    def mk(scale, rot=0, grid=False, entity=None, mirrored=False):
        attribs = {"name": "B"}
        if rot:
            attribs["rotation"] = rot
        if scale == "uniform":
            attribs.update({"xscale": 2, "yscale": 2, "zscale": 2})
        elif scale == "non-uniform":
            attribs.update({"xscale": 2, "yscale": 3, "zscale": 1})
        elif scale == "mirrored":
            attribs.update({"xscale": -2, "yscale": 2, "zscale": 2})
        if grid:
            attribs.update({"row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0})
        if entity is None:
            entity = ei_ent("LWPOLYLINE", {"flags": 0}, points=[[0, 0, 0, 0, 0.5], [4, 0, 0, 0, 0], [4, 3, 0, 0, -0.25]])
        blk_entities = [entity]
        if rot and entity["type"] == "INSERT":
            pass
        blocks = {"B": ei_block(blk_entities)}
        ins = ei_insert("B", attribs)
        # rotated INSERT entity inside block for rotated INSERT kind
        return {"ty": "virtual_block_ref", "insert": ins, "blocks": blocks}

    # block entity variants
    LW = ei_ent("LWPOLYLINE", {"flags": 0}, points=[[0, 0, 0, 0, 0.5], [4, 0, 0, 0, 0], [4, 3, 0, 0, -0.25]])
    ARC = ei_ent("ARC", {"center": [1, 1, 0], "radius": 2, "start_angle": 20, "end_angle": 100})
    CIRCLE = ei_ent("CIRCLE", {"center": [1, 1, 0], "radius": 2})
    ARC0 = ei_ent("ARC", {"center": [0, 0, 0], "radius": 0, "start_angle": 0, "end_angle": 90})
    CIRCLE0 = ei_ent("CIRCLE", {"center": [1, 1, 0], "radius": 0})
    ROT_INS = ei_ent("INSERT", {"name": "C", "insert": [0, 0, 0], "rotation": 30}, )
    # nested block for rotated INSERT
    blocks_nested = {"C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}

    for scale in ("uniform", "non-uniform", "mirrored"):
        for rot in (0, 30):
            for grid in (False, True):
                for ent in (LW, ARC, CIRCLE):
                    attribs = {"name": "B"}
                    if rot:
                        attribs["rotation"] = rot
                    if scale == "uniform":
                        attribs.update({"xscale": 2, "yscale": 2, "zscale": 2})
                    elif scale == "non-uniform":
                        attribs.update({"xscale": 2, "yscale": 3, "zscale": 1})
                    else:
                        attribs.update({"xscale": -2, "yscale": 2, "zscale": 2})
                    if grid:
                        attribs.update({"row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0})
                    # rotated INSERT kind: if rot and entity is INSERT
                    blocks = {"B": ei_block([ent])}
                    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
        # radius 0 non-uniform
        for ent in (ARC0, CIRCLE0):
            attribs = {"name": "B", "xscale": 2, "yscale": 3, "zscale": 1}
            blocks = {"B": ei_block([ent])}
            out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # rotated INSERT entity (block contains an INSERT with rotation)
    attribs = {"name": "B", "xscale": 2, "yscale": 2, "zscale": 2}
    blocks = {"B": ei_block([ei_ent("INSERT", {"name": "C", "insert": [0, 0, 0], "rotation": 30})]), "C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # rotated INSERT grid
    attribs = {"name": "B", "xscale": 2, "yscale": 2, "zscale": 2, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
    blocks = {"B": ei_block([ei_ent("INSERT", {"name": "C", "insert": [0, 0, 0], "rotation": 30})]), "C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # INSERT grid non-rotated
    attribs = {"name": "B", "xscale": 2, "yscale": 3, "zscale": 1, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
    blocks = {"B": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # mirrored INSERT grid
    attribs = {"name": "B", "xscale": -2, "yscale": 2, "zscale": 2, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
    blocks = {"B": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # rotated INSERT for non-uniform and mirrored
    for sc in ({"xscale":2,"yscale":3,"zscale":1}, {"xscale":-2,"yscale":2,"zscale":2}):
        attribs = {"name": "B", "rotation": 30}
        attribs.update(sc)
        blocks = {"B": ei_block([ei_ent("INSERT", {"name": "C", "insert": [0, 0, 0], "rotation": 30})]), "C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
        out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # rotated INSERT grid for all scales
    for sc in ({"xscale":2,"yscale":2,"zscale":2}, {"xscale":2,"yscale":3,"zscale":1}, {"xscale":-2,"yscale":2,"zscale":2}):
        attribs = {"name": "B", "rotation": 30, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
        attribs.update(sc)
        blocks = {"B": ei_block([ei_ent("INSERT", {"name": "C", "insert": [0, 0, 0], "rotation": 30})]), "C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
        out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # INSERT grid uniform
    attribs = {"name": "B", "xscale": 2, "yscale": 2, "zscale": 2, "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
    blocks = {"B": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
    out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    # block whose entity is a grid INSERT
    for sc, label in (({"xscale":2,"yscale":2,"zscale":2}, "u"), ({"xscale":2,"yscale":3,"zscale":1}, "n"), ({"xscale":-2,"yscale":2,"zscale":2}, "m")):
        for rot in (False, True):
            attribs = {"name": "B"}
            attribs.update(sc)
            inner = {"name": "C", "insert": [0, 0, 0], "row_count": 2, "column_count": 2, "row_spacing": 1.0, "column_spacing": 5.0}
            if rot:
                inner["rotation"] = 30
            blocks = {"B": ei_block([ei_ent("INSERT", inner)]), "C": ei_block([ei_ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})])}
            out.append({"ty": "virtual_block_ref", "insert": ei_insert("B", attribs), "blocks": blocks})
    return out


def expected(case):
    if case["ty"] in ("virtual_block_ref", "explode_block_ref"):
        f = ei_f_virtual if case["ty"] == "virtual_block_ref" else ei_f_explode
        r = json.loads(json.dumps(f(case)))
        return r
    if case["ty"] == "upright":
        return json.loads(json.dumps(f_upright(case)))
    return json.loads(json.dumps(f_virtual(case)))


def all_upright_cases():
    return [dict(c, id=f"u{i}") for i, c in enumerate(all_upright())]


def all_virtual_cases():
    return [dict(c, id=f"v{i}") for i, c in enumerate(all_virtual())]


def all_block_cases():
    out = []
    for i, c in enumerate(block_cases()):
        # Rust gets the entities as Python stores them, with all default attributes
        blocks = {
            name: dict(b, entities=[ei_norm(e) for e in b["entities"]])
            for name, b in c["blocks"].items()
        }
        out.append(dict(c, id=f"b{i}", blocks=blocks, insert=ei_norm(c["insert"])))
    return out


@pytest.mark.parametrize("name", ["up"])
def test_upright_explode_upstream(name, tmp_path):
    cases = all_upright_cases() + all_virtual_cases()
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="entity_ops_runner")


@pytest.mark.parametrize("name", ["blk"])
def test_upright_explode_upstream_blocks(name, tmp_path):
    from ._bridge import run_rust_runner
    cases = all_block_cases()
    actual = run_rust_runner(cases, tmp_path, pkg="dxf-entity", bin="explode_runner")
    mismatches = []
    for case in cases:
        want = expected(case)
        got = actual[case["id"]]
        if got != want:
            mismatches.append((case["id"], want, got))
    assert not mismatches, f"Rust/Python mismatches: {mismatches}"
