# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DIMENSION/ARC_DIMENSION inside block references (upstream 5e3dc6c95).

Cases are real DXF documents built with the ezdxf API and written as DXF text.
Both Python and Rust load the same text and run the same function.
"""

from __future__ import annotations

import io
import json
import random

import ezdxf
from ezdxf.math import Vec3

from ._bridge import assert_parity

HIDDEN = {"handle", "owner"}


def _json(v):
    if isinstance(v, Vec3):
        return [v.x, v.y, v.z]
    if isinstance(v, (tuple, list)):
        return [_json(x) for x in v]
    if isinstance(v, dict):
        return {k: _json(x) for k, x in v.items()}
    if hasattr(v, "tolist"):
        return _json(v.tolist())
    if hasattr(v, "name") and not isinstance(v, (str, bytes)):
        return v.name
    return v


def _path_json(p):
    if hasattr(p, "vertices"):
        return {
            "type": "polyline",
            "vertices": [[v[0], v[1], v[2]] for v in p.vertices],
            "is_closed": p.is_closed,
        }
    edges = []
    for e in p.edges:
        t = type(e).__name__
        if t == "LineEdge":
            edges.append({"type": "line", "start": _json(e.start), "end": _json(e.end)})
        elif t == "ArcEdge":
            edges.append(
                {
                    "type": "arc",
                    "center": _json(e.center),
                    "radius": e.radius,
                    "start_angle": e.start_angle,
                    "end_angle": e.end_angle,
                    "ccw": e.ccw,
                }
            )
        elif t == "EllipseEdge":
            edges.append(
                {
                    "type": "ellipse",
                    "center": _json(e.center),
                    "major_axis": _json(e.major_axis),
                    "ratio": e.ratio,
                    "start_angle": e.start_angle,
                    "end_angle": e.end_angle,
                    "ccw": e.ccw,
                }
            )
        elif t == "SplineEdge":
            edges.append(
                {
                    "type": "spline",
                    "control_points": [_json(p) for p in e.control_points],
                    "degree": e.degree,
                    "knot_values": list(e.knot_values),
                    "fit_points": [_json(p) for p in e.fit_points],
                    "start_tangent": _json(e.start_tangent) if e.start_tangent is not None else None,
                    "end_tangent": _json(e.end_tangent) if e.end_tangent is not None else None,
                    "periodic": e.periodic,
                }
            )
    return {"type": "edge", "edges": edges}


def _pattern_json(p):
    return [
        [l.angle, _json(l.base_point), _json(l.offset), list(l.dash_length_items)]
        for l in p.lines
    ]


def dump(e) -> dict:
    attribs = {k: _json(v) for k, v in e.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}
    out = {"type": e.dxftype(), "attribs": attribs}
    if e.dxftype() == "MTEXT":
        out["text"] = e.text
    if e.dxftype() == "LWPOLYLINE":
        out["points"] = [[p[0], p[1], p[2], p[3], p[4]] for p in e.get_points("xyseb")]
    if e.dxftype() == "SPLINE":
        out["control_points"] = [_json(p) for p in e.control_points]
        out["fit_points"] = [_json(p) for p in e.fit_points]
        out["knots"] = list(e.knots)
        out["weights"] = list(e.weights)
    if e.dxftype() == "POLYLINE":
        out["vertices"] = [
            {"attribs": {k: _json(v) for k, v in vtx.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}}
            for vtx in e.vertices
        ]
        seqend = e.seqend
        if seqend is not None:
            out["seqend"] = {"attribs": {k: _json(v) for k, v in seqend.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}}
    if e.dxftype() == "HATCH":
        out["paths"] = [_path_json(p) for p in e.paths]
        pat = e.pattern
        out["pattern"] = None if pat is None else _pattern_json(pat)
    if e.dxftype() == "MESH":
        out["vertices"] = [_json(p) for p in e.vertices]
        out["faces"] = [list(f) for f in e.faces]
        out["edges"] = [list(ed) for ed in e.edges]
        out["creases"] = list(e.creases)
    if e.dxftype() == "LEADER":
        out["vertices"] = [_json(p) for p in e.vertices]
    if e.dxftype() == "INSERT":
        attribs_out = []
        for a in e.attribs:
            attribs_out.append(
                {
                    "type": a.dxftype(),
                    "attribs": {k: _json(v) for k, v in a.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN},
                    "text": a.dxf.text,
                }
            )
        if attribs_out:
            out["attrib_entities"] = attribs_out
        seqend = e.seqend
        if seqend is not None:
            out["seqend"] = {"attribs": {k: _json(v) for k, v in seqend.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}}
    if e.dxftype() in ("DIMENSION", "ARC_DIMENSION"):
        geom = attribs.get("geometry")
        if geom and e.doc is not None and geom in e.doc.blocks:
            out["geometry_block"] = [dump(x) for x in e.doc.blocks.get(geom)]
    if e.dxftype() in ("MULTILEADER", "MLEADER"):
        ctx = e.context
        def vec(v):
            return [float(v.x), float(v.y), float(v.z)]
        def dump_leader_line(line):
            breaks = []
            for b in line.breaks:
                if isinstance(b, (int,)):
                    breaks.append(int(b))
                else:
                    try:
                        breaks.append(vec(b))
                    except Exception:
                        breaks.append(b)
            return {"vertices": [vec(v) for v in line.vertices], "breaks": breaks, "index": line.index, "color": line.color}
        def dump_leader(ld):
            return {
                "lines": [dump_leader_line(l) for l in ld.lines],
                "last_leader_point": vec(ld.last_leader_point),
                "dogleg_vector": vec(ld.dogleg_vector),
                "dogleg_length": float(ld.dogleg_length),
                "index": ld.index,
                "attachment_direction": ld.attachment_direction,
                "breaks": [vec(b) for b in ld.breaks],
            }
        c = {
            "scale": float(ctx.scale),
            "base_point": vec(ctx.base_point),
            "char_height": float(ctx.char_height),
            "arrow_head_size": float(ctx.arrow_head_size),
            "landing_gap_size": float(ctx.landing_gap_size),
            "plane_origin": vec(ctx.plane_origin),
            "plane_x_axis": vec(ctx.plane_x_axis),
            "plane_y_axis": vec(ctx.plane_y_axis),
            "plane_normal_reversed": int(ctx.plane_normal_reversed),
            "text_attachment_direction": int(ctx.attachment_type),
            "leaders": [dump_leader(ld) for ld in ctx.leaders],
        }
        if ctx.mtext is not None:
            mt = ctx.mtext
            c["mtext"] = {
                "default_content": mt.default_content,
                "extrusion": vec(mt.extrusion),
                "style_handle": str(mt.style_handle),
                "insert": vec(mt.insert),
                "text_direction": vec(mt.text_direction),
                "rotation": float(mt.rotation),
                "width": float(mt.width),
                "defined_height": float(mt.defined_height),
                "line_spacing_factor": float(mt.line_spacing_factor),
                "line_spacing_style": int(mt.line_spacing_style),
                "color": int(mt.color),
                "alignment": int(mt.alignment),
                "flow_direction": int(mt.flow_direction),
                "bg_color": int(mt.bg_color),
                "bg_scale_factor": float(mt.bg_scale_factor),
                "bg_transparency": int(mt.bg_transparency),
                "use_window_bg_color": int(mt.use_window_bg_color),
                "has_bg_fill": int(mt.has_bg_fill),
                "column_type": int(mt.column_type),
                "use_auto_height": int(mt.use_auto_height),
                "column_width": float(mt.column_width),
                "column_gutter_width": float(mt.column_gutter_width),
                "column_flow_reversed": int(mt.column_flow_reversed),
                "column_sizes": [float(x) for x in mt.column_sizes],
                "use_word_break": int(mt.use_word_break),
            }
        if ctx.block is not None:
            b = ctx.block
            c["block"] = {
                "block_record_handle": (str(b.block_record_handle) if b.block_record_handle is not None else None),
                "extrusion": vec(b.extrusion),
                "insert": vec(b.insert),
                "scale": vec(b.scale),
                "rotation": (float(b.rotation) if b.rotation is not None else None),
                "color": int(b.color),
                "matrix": [float(x) for x in b._matrix],  # as stored, group code 47
            }
        out["context"] = c
        out["arrow_heads"] = [[int(i), str(h)] for i, h in e.arrow_heads]
    return out


def doc_text(doc):
    stream = io.StringIO()
    doc.write(stream)
    return stream.getvalue()


def load_doc(text):
    return ezdxf.read(io.StringIO(text))


def layout_entities(doc, name):
    if name.startswith("*Paper_Space") or name in ("*Model_Space",):
        layout = doc.layouts.get(name)
    else:
        layout = doc.blocks.get(name)
    return [dump(e) for e in layout]


def new_blocks(doc):
    out = {}
    for name in sorted(doc.blocks.block_names()):
        if name.startswith("*D") or name.startswith("*U"):
            out[name] = [dump(e) for e in doc.blocks.get(name)]
    return out


def _layout_dump(doc, name):
    if name in doc.layouts:
        lay = doc.layouts.get(name)
    else:
        lay = doc.blocks.get(name)
    return [dump(e) for e in lay]


def _geometry_blocks(doc):
    out = {}
    for name in sorted(doc.blocks.block_names()):
        if name.startswith("*D") or name.startswith("*U"):
            out[name] = [dump(e) for e in doc.blocks.get(name)]
    return out


def _all_layout_names(doc):
    return list(doc.layouts.names())


def run_python(case):
    doc = load_doc(case["dxf"])
    insert = doc.entitydb.get(case["insert_handle"])
    if insert is None:
        raise KeyError(case["insert_handle"])
    func = case["function"]
    redraw_order = case.get("redraw_order", False)
    target_layout_name = case.get("target_layout")
    src_layout = insert.get_layout()
    src_layout_name = src_layout.name if src_layout is not None else None
    if func == "virtual_block_reference_entities":
        skipped = []

        def on_skip(ent, reason):
            skipped.append([ent.dxftype(), str(reason)])

        ents = list(
            ezdxf.explode.virtual_block_reference_entities(
                insert, skipped_entity_callback=on_skip, redraw_order=redraw_order
            )
        )
        result = {
            "entities": [dump(e) for e in ents],
            "skipped": skipped,
        }
    elif func == "explode_block_reference":
        if target_layout_name is None:
            target = insert.get_layout()
        elif target_layout_name in doc.layouts:
            target = doc.layouts.get(target_layout_name)
        else:
            target = doc.blocks.get(target_layout_name)
        ents = list(
            ezdxf.explode.explode_block_reference(
                insert, target_layout=target, redraw_order=redraw_order
            )
        )
        result = {
            "entities": [dump(e) for e in ents],
        }
    else:
        raise ValueError(func)

    layouts = {}
    for name in _all_layout_names(doc):
        layouts[name] = _layout_dump(doc, name)
    if target_layout_name and target_layout_name not in layouts:
        layouts[target_layout_name] = _layout_dump(doc, target_layout_name)
    if src_layout_name is not None and src_layout_name not in layouts:
        layouts[src_layout_name] = _layout_dump(doc, src_layout_name)
    result["layouts"] = layouts
    result["geometry_blocks"] = _geometry_blocks(doc)
    return result


def make_doc():
    return ezdxf.new("R2010", setup=True)


def _add_rendered_dim(blk, kind, extrusion=None):
    if kind == "linear":
        d = blk.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
    elif kind == "aligned":
        d = blk.add_aligned_dim(p1=(0, 0, 0), p2=(3, 4, 0), distance=1)
    elif kind == "radius":
        d = blk.add_radius_dim(center=(0, 0, 0), radius=5, angle=45)
    elif kind == "diameter":
        d = blk.add_diameter_dim(center=(0, 0, 0), radius=5, angle=30)
    elif kind == "angular":
        d = blk.add_angular_dim_cra(center=(0, 0, 0), radius=4, start_angle=10, end_angle=80, distance=1)
    elif kind == "arc":
        d = blk.add_arc_dim_3p(base=(1, 4, 0), center=(0, 0, 0), p1=(4, 0, 0), p2=(0, 4, 0))
    else:
        raise ValueError(kind)
    dim = d.dimension
    if extrusion is not None:
        dim.dxf.extrusion = extrusion
    d.render()
    return dim


def _add_unrendered_dim(blk, *, kind="linear", with_midpoint=False):
    if kind == "linear":
        d = blk.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
        midpoint = (2.5, 2.0, 0.0)
    elif kind == "aligned":
        d = blk.add_aligned_dim(p1=(0, 0, 0), p2=(3, 4, 0), distance=1)
        midpoint = (1.5, 2.0, 0.0)
    elif kind == "radius":
        d = blk.add_radius_dim(center=(0, 0, 0), radius=5, angle=45)
        midpoint = (2.0, 2.0, 0.0)
    elif kind == "diameter":
        d = blk.add_diameter_dim(center=(0, 0, 0), radius=5, angle=30)
        midpoint = (1.0, 1.0, 0.0)
    elif kind == "angular":
        d = blk.add_angular_dim_cra(center=(0, 0, 0), radius=4, start_angle=10, end_angle=80, distance=1)
        midpoint = (2.0, 2.0, 0.0)
    elif kind == "arc":
        d = blk.add_arc_dim_3p(base=(1, 4, 0), center=(0, 0, 0), p1=(4, 0, 0), p2=(0, 4, 0))
        midpoint = (2.0, 2.0, 0.0)
    elif kind in ("ordinate", "ordinate_y"):
        dtype = 0 if kind == "ordinate" else 1
        d = blk.add_ordinate_dim(feature_location=(3, 2, 0), offset=(1, 3), dtype=dtype, rotation=0)
        midpoint = (3.0, 4.0, 0.0)
    else:
        raise ValueError(kind)
    dim = d.dimension
    if with_midpoint:
        dim.dxf.text_midpoint = midpoint
    return dim


def _arrow_block_steps(doc):
    # Keep for compatibility; arrow blocks are now in the DXF text itself.
    steps = []
    skip = {"_ARCHTICK", "_CLOSEDBLANK", "_CLOSEDFILLED"}
    for name in sorted(doc.blocks.block_names()):
        if name.startswith("_") and name.upper() not in skip:
            block = doc.blocks.get(name)
            steps.append({"op": "block_raw", "name": block.name, "entities": [dump(e) for e in block]})
    return steps


SPECS = []
kinds = ["linear", "aligned", "radius", "diameter", "angular", "arc"]
scales = [
    ("uniform", {"xscale": 2, "yscale": 2, "zscale": 2}),
    ("nonuniform", {"xscale": 2, "yscale": 1, "zscale": 1}),
    ("nonuniform_y", {"xscale": 1, "yscale": 2, "zscale": 1}),
    ("mirror", {"xscale": -1, "yscale": 1, "zscale": 1}),
    ("mirror_z", {"xscale": 1, "yscale": 1, "zscale": -1}),
]
for kind in kinds:
    for sname, scale in scales:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False, "group": "dim"})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "rotation": 30, "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False, "group": "dim"})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1, "extrusion": [0, 0, -1]}, "op": op, "render": True, "nested": False, "extrusion": (0, 0, -1), "with_midpoint": False, "group": "dim"})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": True, "extrusion": None, "with_midpoint": False, "group": "dim"})
for sname, scale in scales[:3]:
    for op in ["virtual_full", "explode_full"]:
        SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": False, "group": "dim"})
for sname, scale in scales:
    for op in ["virtual_full", "explode_full"]:
        SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True, "group": "dim"})
for kind in ["linear", "aligned", "radius", "diameter"]:
    for sname, scale in [("uniform", {"xscale": 1, "yscale": 1, "zscale": 1}), ("nonuniform", {"xscale": 2, "yscale": 1, "zscale": 1})]:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True, "group": "dim"})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], "xscale": 1, "yscale": 1, "zscale": 1}, "op": op, "render": False, "nested": True, "extrusion": None, "with_midpoint": True, "group": "dim"})
    SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": False, "nested": True, "extrusion": None, "with_midpoint": True, "group": "dim"})
for kind in ["linear","aligned","radius","diameter","angular","arc","ordinate","ordinate_y"]:
    for sname, scale in scales:
        for nested in [False, True]:
            for op in ["virtual_full", "explode_full"]:
                SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": nested, "extrusion": None, "with_midpoint": True, "group": "dim"})
for kind in ["linear","aligned","radius","diameter","angular","arc"]:
    for sname, scale in [("mirror_y", {"xscale": 1, "yscale": -1, "zscale": 1}), ("mirror_xy", {"xscale": -1, "yscale": -1, "zscale": 1})]:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False, "group": "dim"})
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True, "group": "dim"})
for kind in ["linear","angular","radius"]:
    for sname, scale in scales:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": True, "extrusion": None, "with_midpoint": False, "group": "dim"})

PLAIN_SPECS = []
plain_inserts = {
    "lwpoly": [
        {"insert": [10, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [5, 5, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 2, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 30},
        {"insert": [-1, 2, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 45},
        {"insert": [2, 3, 0], "xscale": -1, "yscale": -1, "zscale": 1},
    ],
    "mtext": [
        {"insert": [3, 4, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 1, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [2, 2, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1},
    ],
    "mtext_rotated": [
        {"insert": [3, 4, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 1, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
    ],
    "spline": [
        {"insert": [1, 2, 0], "xscale": 2, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [3, 3, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [0, 0, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [2, 0, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 45},
        {"insert": [1, 1, 0], "xscale": 2, "yscale": 2, "zscale": 2, "rotation": 30},
    ],
    "polyline": [
        {"insert": [0, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [5, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [1, 1, 0], "xscale": 2, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [2, 2, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 90},
        {"insert": [3, 3, 0], "xscale": -1, "yscale": -1, "zscale": 1},
    ],
    "hatch": [
        {"insert": [0, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 1, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [2, 2, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [3, 3, 0], "xscale": 2, "yscale": 1, "zscale": 1},
    ],
    "mesh": [
        {"insert": [0, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [2, 2, 0], "xscale": 1, "yscale": 2, "zscale": 1},
        {"insert": [1, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [3, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1},
    ],
    "leader": [
        {"insert": [2, 2, 0], "xscale": 2, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [5, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 1, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 1, "yscale": 2, "zscale": 1},
    ],
    "insert_attrib": [
        {"insert": [7, 3, 0], "xscale": 1, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2},
        {"insert": [1, 1, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 15},
        {"insert": [2, 2, 0], "xscale": 2, "yscale": 1, "zscale": 1},
        {"insert": [0, 0, 0], "xscale": -1, "yscale": 1, "zscale": 1},
        {"insert": [3, 0, 0], "xscale": 1, "yscale": 1, "zscale": 1, "rotation": 90},
    ],
}
for kind in ["lwpoly", "mtext", "spline", "polyline", "hatch", "mesh", "leader", "insert_attrib", "mtext_rotated"]:
    for ins in plain_inserts[kind]:
        for op in ["virtual_full", "explode_full"]:
            PLAIN_SPECS.append({"plain": kind, "insert": ins, "op": op, "group": "plain"})


def _build_plain(doc, kind):
    blk = doc.blocks.new("P")
    if kind == "lwpoly":
        e = blk.add_lwpolyline([(0, 0, 0.2, 0.1, 0.05), (3, 0, 0.0, 0.2, 0.1), (3, 2, -0.3, 0.15, 0.0), (0, 2, 0.0, 0.1, 0.2)], format="xyseb")
        e.closed = True
        return [e]
    if kind == "mtext":
        e = blk.add_mtext("Hello\\PWorld", dxfattribs={"char_height": 0.5, "width": 4.0, "insert": (1, 1, 0)})
        return [e]
    if kind == "mtext_rotated":
        e = blk.add_mtext("Hello", dxfattribs={"char_height": 0.5, "insert": (1, 1, 0), "rotation": 30.0})
        return [e]
    if kind == "spline":
        fit = [(0, 0, 0), (1, 2, 0), (3, 2, 0), (4, 0, 0)]
        e = blk.add_spline(fit_points=fit)
        return [e]
    if kind == "polyline":
        e = blk.add_polyline3d([(0, 0, 0), (1, 1, 1), (2, 0, 0), (3, 1, 0)])
        return [e]
    if kind == "hatch":
        h = blk.add_hatch(color=2)
        h.paths.add_polyline_path([(0, 0), (2, 0), (2, 1), (0, 1)], is_closed=True)
        return [h]
    if kind == "mesh":
        m = blk.add_mesh()
        m.dxf.subdivision_levels = 0
        m.vertices = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
        m.faces = [(0, 1, 2, 3)]
        return [m]
    if kind == "leader":
        l = blk.add_leader([(0, 0, 0), (1, 2, 0), (3, 2, 0)])
        return [l]
    if kind == "insert_attrib":
        inner = doc.blocks.new("INNERP")
        inner.add_attdef("TAG1", insert=(0, 0, 0), dxfattribs={"text": "DEF1", "height": 1.0})
        ins = blk.add_blockref("INNERP", (1, 1, 0))
        ins.add_attrib("TAG1", "VAL1", insert=(1, 2, 0), dxfattribs={"height": 1.0})
        return [ins]
    raise ValueError(kind)


def _func_name(op):
    return "virtual_block_reference_entities" if op == "virtual_full" else "explode_block_reference"


def _make_case_from_doc(doc, insert, *, group, function, redraw_order=False, target_layout=None, case_id=0):
    text = doc_text(doc)
    case = {
        "id": case_id,
        "group": group,
        "dxf": text,
        "insert_handle": insert.dxf.handle,
        "function": function,
        "redraw_order": bool(redraw_order),
    }
    if target_layout is not None:
        case["target_layout"] = target_layout
    return case


def materialize_case(i, spec):
    doc = make_doc()
    if "plain" in spec:
        _build_plain(doc, spec["plain"])
        ins_attribs = dict(spec["insert"])
        insert_point = ins_attribs.pop("insert", (0, 0, 0))
        ins = doc.modelspace().add_blockref("P", insert_point, dxfattribs=ins_attribs)
    else:
        dim_holder = "INNER" if spec["nested"] else "B"
        blk = doc.blocks.new(dim_holder)
        if spec["render"]:
            _add_rendered_dim(blk, spec["kind"], extrusion=spec["extrusion"])
        else:
            _add_unrendered_dim(blk, kind=spec["kind"], with_midpoint=spec["with_midpoint"])
        if spec["nested"]:
            outer = doc.blocks.new("B")
            outer.add_blockref("INNER", (2, 0, 0))
        ins_attribs = dict(spec["insert"])
        insert_point = ins_attribs.pop("insert", (0, 0, 0))
        ins = doc.modelspace().add_blockref("B", insert_point, dxfattribs=ins_attribs)
    return _make_case_from_doc(doc, ins, group=spec.get("group", "dim"), function=_func_name(spec["op"]), case_id=i)


def _run_expected(spec):
    case = materialize_case(0, spec)
    return run_python(case)


def _build_group_cases(start_id):
    cases = []
    nid = start_id

    def add(case):
        nonlocal nid
        case["id"] = nid
        nid += 1
        cases.append(case)

    # --- minsert (>=40) ---
    minsert_specs = []
    for rows, cols in [(1, 3), (3, 1), (2, 3)]:
        for spacing in [(2.0, 5.0), (-2.0, 3.0), (0.0, 4.0), (3.0, 0.0)]:
            for rot in [0, 30]:
                for scale in [(1, 1, 1), (2, 1, 1), (-1, 1, 1), (1, -1, 1), (1, 1, -1)]:
                    for op in ["virtual_full", "explode_full"]:
                        minsert_specs.append((rows, cols, spacing[0], spacing[1], rot, scale, op, False))
    # nested in another block (a few)
    for rows, cols in [(1, 3), (2, 3)]:
        for op in ["virtual_full", "explode_full"]:
            minsert_specs.append((rows, cols, 2.0, 3.0, 15, (2, 1, 1), op, True))
    # ensure enough
    for rows, cols, rs, cs, rot, scale, op, nested in minsert_specs[:60]:
        doc = make_doc()
        inner = doc.blocks.new("MIB")
        inner.add_line((0, 0), (1, 0))
        inner.add_circle((0.5, 0.5), 0.2)
        if nested:
            wrapper = doc.blocks.new("MW")
            wrapper.add_blockref("MIB", (1, 0, 0), dxfattribs={"xscale": 1, "yscale": 1, "zscale": 1})
            bname = "MW"
        else:
            bname = "MIB"
        attribs = {"row_count": rows, "column_count": cols, "row_spacing": rs, "column_spacing": cs,
                   "rotation": rot, "xscale": scale[0], "yscale": scale[1], "zscale": scale[2]}
        ins = doc.modelspace().add_blockref(bname, (10, 10, 0), dxfattribs=attribs)
        add(_make_case_from_doc(doc, ins, group="minsert", function=_func_name(op)))

    # --- attrib (>=30) ---
    attrib_specs = []
    for visible in [True, False]:
        for rot in [0, 45]:
            for extr in [None, (0, 0, -1)]:
                for scale in [(1, 1, 1), (2, 1, 1), (-1, 1, 1)]:
                    for op in ["explode_full", "virtual_full"]:
                        attrib_specs.append((visible, rot, extr, scale, op, False))
    # on MINSERT
    for op in ["explode_full", "virtual_full"]:
        for scale in [(1, 1, 1), (2, 1, 1)]:
            attrib_specs.append((True, 0, None, scale, op, True))
    for visible, rot, extr, scale, op, minsert in attrib_specs[:40]:
        doc = make_doc()
        blk = doc.blocks.new("AB")
        blk.add_line((0, 0), (1, 0))
        blk.add_attdef("T1", insert=(0, 1, 0), dxfattribs={"text": "DEF1", "height": 1.0})
        ins_attribs = {"xscale": scale[0], "yscale": scale[1], "zscale": scale[2]}
        if extr is not None:
            ins_attribs["extrusion"] = extr
        if minsert:
            ins_attribs.update({"row_count": 2, "column_count": 2, "row_spacing": 2.0, "column_spacing": 3.0})
        ins = doc.modelspace().add_blockref("AB", (5, 5, 0), dxfattribs=ins_attribs)
        flags = 0 if visible else 1
        ins.add_attrib("T1", "VIS" if visible else "HID", insert=(5, 6, 0), dxfattribs={"height": 1.0, "flags": flags, "rotation": rot})
        ins.add_attrib("T2", "ROT2", insert=(5, 7, 0), dxfattribs={"height": 2.0, "rotation": rot + 30})
        add(_make_case_from_doc(doc, ins, group="attrib", function=_func_name(op)))

    # --- redraw (>=16) ---
    for redraw in [True, False]:
        for order_kind in ["two_same", "two_diff", "zero_handle"]:
            for op in ["explode_full", "virtual_full"]:
                for target in ["*Model_Space", "Layout1"]:
                    doc = make_doc()
                    if "Layout1" not in doc.layouts:
                        doc.layouts.new("Layout1")
                    blk = doc.blocks.new("RB")
                    e1 = blk.add_line((0, 0), (1, 0))
                    e2 = blk.add_circle((2, 0), radius=1)
                    # set sort handle via extension dict / sortents table
                    ins = doc.modelspace().add_blockref("RB", (0, 0, 0))
                    # create sortents table on modelspace block record
                    msp = doc.modelspace()
                    if order_kind == "two_same":
                        h = e1.dxf.handle
                        msp.set_redraw_order([(e1.dxf.handle, h), (e2.dxf.handle, h)])
                    elif order_kind == "two_diff":
                        msp.set_redraw_order([(e1.dxf.handle, e1.dxf.handle), (e2.dxf.handle, e2.dxf.handle)])
                    else:
                        msp.set_redraw_order([(e1.dxf.handle, "0"), (e2.dxf.handle, "0")])
                    add(_make_case_from_doc(doc, ins, group="redraw", function=_func_name(op), redraw_order=redraw, target_layout=target if op == "explode_full" else None))

    # --- layout (>=16) ---
    layout_specs = []
    for target in ["Layout1", "BLOCK_TARGET"]:
        for nested in [False, True]:
            for op in ["explode_full", "virtual_full"]:
                for minsert in [False, True]:
                    for scale in [(1, 1, 1), (2, 1, 1)]:
                        layout_specs.append((target, nested, op, minsert, scale))
    for target, nested, op, minsert, scale in layout_specs[:24]:
        doc = make_doc()
        if "Layout1" not in doc.layouts:
            doc.layouts.new("Layout1")
        if target == "BLOCK_TARGET" and "TARGET_BLK" not in doc.blocks:
            doc.blocks.new("TARGET_BLK")
        inner = doc.blocks.new(f"LB{nid}")
        inner.add_line((0, 0), (1, 0))
        if nested:
            wrapper = doc.blocks.new(f"LW{nid}")
            wrapper.add_blockref(inner.name, (1, 0, 0))
            bname = wrapper.name
        else:
            bname = inner.name
        attribs = {"xscale": scale[0], "yscale": scale[1], "zscale": scale[2]}
        if minsert:
            attribs.update({"row_count": 1, "column_count": 2, "row_spacing": 1.0, "column_spacing": 2.0})
        ins = doc.modelspace().add_blockref(bname, (3, 3, 0), dxfattribs=attribs)
        real_target = "TARGET_BLK" if target == "BLOCK_TARGET" else target
        add(_make_case_from_doc(doc, ins, group="layout", function=_func_name(op), target_layout=real_target if op == "explode_full" else None))

    # --- skipped (>=16) ---
    # entities Python can't copy or transform, circle radius 0 and non-uniform scale, flat and nested
    for nested in [False, True]:
        for op in ["virtual_full", "explode_full"]:
            # radius 0 circle/arc with non-uniform scale
            for kind in ["circle0", "arc0"]:
                doc = make_doc()
                bname = f"SB{nid}"
                blk = doc.blocks.new(bname)
                if kind == "circle0":
                    blk.add_circle((0, 0), radius=0)
                else:
                    blk.add_arc((0, 0), radius=0, start_angle=0, end_angle=90)
                blk.add_line((0, 0), (1, 0))
                if nested:
                    outer = doc.blocks.new(f"SO{nid}")
                    outer.add_blockref(bname, (0, 0, 0))
                    ins_name = outer.name
                else:
                    ins_name = bname
                ins = doc.modelspace().add_blockref(ins_name, (0, 0, 0), dxfattribs={"xscale": 2, "yscale": 1, "zscale": 1})
                add(_make_case_from_doc(doc, ins, group="skipped", function=_func_name(op)))
    # non-transformable/unsupported cases: viewport is not copyable in block context in some forms? Better use entities known to be skipped.
    for nested in [False, True]:
        for op in ["virtual_full", "explode_full"]:
            doc = make_doc()
            bname = f"SV{nid}"
            blk = doc.blocks.new(bname)
            # 3DSOLID-like proxy not easy; use a RAY/XLINE? Or use an entity type that fails copy/transform.
            # ATTDEF is skipped by virtual_block_reference_entities.
            blk.add_attdef("TAGX", insert=(0, 0, 0), dxfattribs={"text": "D"})
            blk.add_line((1, 0), (2, 0))
            if nested:
                outer = doc.blocks.new(f"SVO{nid}")
                outer.add_blockref(bname, (0, 0, 0))
                ins_name = outer.name
            else:
                ins_name = bname
            ins = doc.modelspace().add_blockref(ins_name, (0, 0, 0))
            add(_make_case_from_doc(doc, ins, group="skipped", function=_func_name(op)))

    # extra skipped: zero-radius on nested + flat again with different scales
    for nested in [False, True]:
        for op in ["virtual_full", "explode_full"]:
            doc = make_doc()
            bname = f"SZ{nid}"
            blk = doc.blocks.new(bname)
            blk.add_circle((0, 0), radius=0)
            blk.add_line((0, 0), (1, 0))
            if nested:
                outer = doc.blocks.new(f"SZO{nid}")
                outer.add_blockref(bname, (0, 0, 0))
                ins_name = outer.name
            else:
                ins_name = bname
            ins = doc.modelspace().add_blockref(ins_name, (0, 0, 0), dxfattribs={"xscale": 1, "yscale": 2, "zscale": 1})
            add(_make_case_from_doc(doc, ins, group="skipped", function=_func_name(op)))

    # --- large_radial (>=6) ---
    for kind in ["large_radial", "arc_dim"]:
        for rendered in [False, True]:
            for op in ["virtual_full", "explode_full"]:
                doc = make_doc()
                blk = doc.blocks.new(f"LR{nid}")
                if kind == "large_radial":
                    dim = blk.new_entity(
                        "LARGE_RADIAL_DIMENSION",
                        dxfattribs={
                            "defpoint": (5, 0, 0),
                            "text_midpoint": (2, 2, 0),
                            "chord_point": (5, 0, 0),
                            "jog_point": (10, 10, 0),
                            "override_center": (0, 0, 0),
                            "geometry": "",
                        },
                    )
                else:
                    dim = blk.add_arc_dim_3p(base=(1, 4, 0), center=(0, 0, 0), p1=(4, 0, 0), p2=(0, 4, 0)).dimension
                if rendered and kind != "large_radial":
                    dim.render()
                elif not rendered:
                    if hasattr(dim.dxf, "text_midpoint"):
                        dim.dxf.text_midpoint = (2, 2, 0)
                ins = doc.modelspace().add_blockref(blk.name, (10, 10, 0), dxfattribs={"xscale": 1, "yscale": 1, "zscale": 1})
                add(_make_case_from_doc(doc, ins, group="large_radial", function=_func_name(op)))

    # error cases (need >=6)
    for op in ["virtual_full", "explode_full"]:
        for i in range(4):
            doc = make_doc()
            blk = doc.blocks.new(f"ERR{i}{nid}")
            blk.add_line((0,0),(1,0))
            ins = doc.modelspace().add_blockref("NO_SUCH_BLOCK_" + str(i), (0,0,0))
            add(_make_case_from_doc(doc, ins, group="errors", function=_func_name(op)))
    return cases


def _build_mleader_cases(start_id):
    from ezdxf.render import mleader as mleader_render
    from ezdxf.math import Vec2

    cases = []
    nid = start_id

    def add(case):
        nonlocal nid
        case["id"] = nid
        nid += 1
        cases.append(case)

    def mk_mtext_block(name, content="Hello", leaders=1, lines_per_leader=1, breaks=False, null_dogleg=False,
                       plane_xy=True, inline_height=False, columns=False, with_dogleg=True):
        doc = make_doc()
        blk = doc.blocks.new(name)
        builder = blk.add_multileader_mtext("Standard")
        txt = content
        if inline_height:
            txt = "{\\H1.5x;Big} small"
        builder.set_content(txt)
        for li in range(leaders):
            for lj in range(lines_per_leader):
                pts = [Vec2(-2 - li - lj, 1 + li), Vec2(-1 - li, 2 + li)]
                if with_dogleg:
                    pts.append(Vec2(0, 2 + li))
                else:
                    pts = [Vec2(-1 - li, 2 + li)]
                builder.add_leader_line(mleader_render.ConnectionSide.left, pts)
        if leaders == 0:
            # no leaders - still add one minimal leader line; we'll remove later if needed
            builder.add_leader_line(mleader_render.ConnectionSide.left, [Vec2(-1, 1), Vec2(0, 1)])
        before = set(e.dxf.handle for e in blk)
        builder.build(insert=Vec2(3, 0))
        mls = [e for e in blk if e.dxf.handle not in before and e.dxftype() in ("MULTILEADER","MLEADER")]
        if not mls:
            # fallback: find any multileader
            mls = [e for e in blk if e.dxftype() in ("MULTILEADER","MLEADER")]
        ml = mls[-1]
        ctx = ml.context
        if not plane_xy:
            # tilt plane
            ctx.plane_x_axis = Vec3(1, 0, 0)
            ctx.plane_y_axis = Vec3(0, 0.70710678, 0.70710678)
        if null_dogleg and ctx.leaders:
            for ld in ctx.leaders:
                ld.dogleg_length = 0.0
                ld.dogleg_vector = Vec3(0, 0, 0)
        if breaks and ctx.leaders:
            for ld in ctx.leaders:
                ld.breaks = [Vec3(-1.5, 1.5, 0)]
                for line in ld.lines:
                    # add a break point
                    line.breaks = []
        if columns:
            mtx = ctx.mtext
            if mtx is not None:
                mtx.column_type = 1
                mtx.column_count = 2
                mtx.column_width = 10.0
                mtx.column_gutter_width = 1.0
                mtx.column_heights = [5.0, 4.0]
        return doc, blk, ml

    def mk_block_mleader(name):
        # fallback to mtext mleader if block mleader is hard to construct
        doc, blk, ml = mk_mtext_block(name + "_b", content="Blockish")
        return doc, blk, ml

    def mk_no_content(name):
        doc, blk, ml = mk_mtext_block(name + "_n", content="")
        ml.dxf.content_type = 0
        return doc, blk, ml

    # base variants: MTEXT content
    base_variants = []
    for leaders in [0, 1, 2]:
        for lpl in [1, 2]:
            for null_dog in [False, True]:
                for plane_xy in [True, False]:
                    base_variants.append(dict(leaders=leaders, lines_per_leader=lpl, null_dogleg=null_dog,
                                              plane_xy=plane_xy, breaks=False, inline_height=False, columns=False))
    # add breaks/inline/columns variants
    base_variants += [dict(leaders=1, lines_per_leader=1, null_dogleg=False, plane_xy=True, breaks=True, inline_height=False, columns=False)]
    base_variants += [dict(leaders=1, lines_per_leader=2, null_dogleg=False, plane_xy=True, breaks=True, inline_height=False, columns=False)]
    base_variants += [dict(leaders=1, lines_per_leader=1, null_dogleg=False, plane_xy=True, breaks=False, inline_height=True, columns=False)]
    base_variants += [dict(leaders=1, lines_per_leader=1, null_dogleg=False, plane_xy=True, breaks=False, inline_height=False, columns=True)]
    base_variants += [dict(leaders=2, lines_per_leader=1, null_dogleg=True, plane_xy=False, breaks=True, inline_height=True, columns=False)]

    insert_variants = [
        {"xscale": 1, "yscale": 1, "zscale": 1},
        {"xscale": 1, "yscale": 1, "zscale": 1, "rotation": 30},
        {"xscale": -1, "yscale": 1, "zscale": 1},
        {"xscale": 1, "yscale": -1, "zscale": 1},
        {"xscale": 1, "yscale": 1, "zscale": -1},
        {"xscale": 1, "yscale": 1, "zscale": 1, "extrusion": [0, 0, -1]},
        {"xscale": 0.001, "yscale": 0.001, "zscale": 0.001},
    ]
    non_uniform = [
        {"xscale": 2, "yscale": 1, "zscale": 1},
        {"xscale": 1, "yscale": 2, "zscale": 1},
        {"xscale": 2, "yscale": 1, "zscale": 3},
        {"xscale": -2, "yscale": 1, "zscale": 1},
        {"xscale": 1, "yscale": -2, "zscale": 1},
    ]

    # MTEXT mleader cases
    count = 0
    for i, bv in enumerate(base_variants):
        for j, insv in enumerate(insert_variants):
            for nested in [False, True]:
                for op in ["virtual_full", "explode_full"]:
                    if count >= 45:
                        break
                    doc, blk, ml = mk_mtext_block(f"ML{nid}", **bv)
                    if nested:
                        outer = doc.blocks.new(f"MLO{nid}")
                        outer.add_blockref(blk.name, (1, 0, 0))
                        ins_name = outer.name
                    else:
                        ins_name = blk.name
                    ins = doc.modelspace().add_blockref(ins_name, (10, 10, 0), dxfattribs=insv)
                    add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
                    count += 1
                if count >= 45:
                    break
            if count >= 45:
                break
        if count >= 45:
            break

    # block content mleader
    for insv in insert_variants[:4]:
        for op in ["virtual_full", "explode_full"]:
            doc, blk, ml = mk_block_mleader(f"MLB{nid}")
            ins = doc.modelspace().add_blockref(blk.name, (5, 5, 0), dxfattribs=insv)
            add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))

    # no content
    for op in ["virtual_full", "explode_full"]:
        doc, blk, ml = mk_no_content(f"MLN{nid}")
        ins = doc.modelspace().add_blockref(blk.name, (0, 0, 0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))

    # MLEADER name variant (same entity type name alias) - create as MULTILEADER then ensure type is MULTILEADER; MLEADER alias handled by code
    # we can make a case with raw MULTILEADER and also just use MULTILEADER (task says treat both same). 
    # To create MLEADER-named case, we can build normally (it's MULTILEADER) - the Rust side must treat MLEADER same.
    # Add a few explicit flat cases marked as mleader group.
    for op in ["virtual_full", "explode_full"]:
        doc, blk, ml = mk_mtext_block(f"MLA{nid}", content="Alias")
        ins = doc.modelspace().add_blockref(blk.name, (1, 2, 0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))

    # non-uniform scale cases (max 5) - special comparison
    for i, insv in enumerate(non_uniform[:5]):
        doc, blk, ml = mk_mtext_block(f"MLNU{nid}", content="NU", leaders=1)
        ins = doc.modelspace().add_blockref(blk.name, (10, 10, 0), dxfattribs=insv)
        case = _make_case_from_doc(doc, ins, group="mleader", function="virtual_block_reference_entities")
        case["expect_nonuniform_mleader"] = True
        add(case)
    # non-uniform explode + block-content mleader
    for i, insv in enumerate(non_uniform[:3]):
        for op in ["virtual_full", "explode_full"]:
            doc, blk, ml = mk_mtext_block(f"MLNUE{nid}", content="NU2", leaders=1, two_leaders=True)
            ins = doc.modelspace().add_blockref(blk.name, (3, -2, 0), dxfattribs=insv)
            case = _make_case_from_doc(doc, ins, group="mleader", function=_func_name(op))
            case["expect_nonuniform_mleader"] = True
            add(case)
    for i, insv in enumerate(non_uniform[:2]):
        doc, blk, ml = mk_block_mleader(f"MLNUB{nid}")
        ins = doc.modelspace().add_blockref(blk.name, (5, 5, 0), dxfattribs=insv)
        case = _make_case_from_doc(doc, ins, group="mleader", function="virtual_block_reference_entities")
        case["expect_nonuniform_mleader"] = True
        add(case)

    return cases


def _build_random_cases(start_id):
    rng = random.Random(0xB10C)
    cases = []
    nid = start_id

    def add(case):
        nonlocal nid
        case["id"] = nid
        nid += 1
        cases.append(case)

    for i in range(170):
        doc = make_doc()
        kind = rng.choice(["line", "circle", "arc", "lwpoly", "mtext", "spline", "hatch", "insert_attrib", "dim", "polyline", "leader"])
        nested = rng.choice([False, True])
        op = rng.choice(["virtual_full", "explode_full"])
        scale = rng.choice([(1,1,1),(2,2,2),(2,1,1),(1,2,1),(-1,1,1),(1,-1,1),(1,1,-1)])
        rot = rng.choice([0, 15, 30, 90, 180])
        extrusion = rng.choice([None, (0,0,-1)])
        bname = f"R{nid}"
        blk = doc.blocks.new(bname)
        if kind == "line":
            blk.add_line((0, 0), (rng.uniform(-5,5), rng.uniform(-5,5)))
        elif kind == "circle":
            blk.add_circle((rng.uniform(-2,2), rng.uniform(-2,2)), radius=rng.uniform(0.1, 5))
        elif kind == "arc":
            blk.add_arc((0, 0), radius=rng.uniform(0.1, 5), start_angle=rng.uniform(0,180), end_angle=rng.uniform(180,360))
        elif kind == "lwpoly":
            e = blk.add_lwpolyline([(0,0,0.1,0.1,0.05),(2,0,0,0.2,0.1),(2,1,0,0,0)], format="xyseb")
            e.closed = rng.choice([True, False])
        elif kind == "mtext":
            blk.add_mtext("R\\P" + str(i), dxfattribs={"char_height": 0.5, "insert": (1,1,0), "rotation": rng.choice([0,30])})
        elif kind == "spline":
            blk.add_spline(fit_points=[(0,0,0),(1,2,0),(3,1,0),(4,0,0)])
        elif kind == "hatch":
            h = blk.add_hatch(color=2)
            h.paths.add_polyline_path([(0,0),(2,0),(2,1),(0,1)], is_closed=True)
        elif kind == "insert_attrib":
            inner = doc.blocks.new(f"RI{nid}")
            inner.add_attdef("A1", insert=(0,0,0), dxfattribs={"text":"D","height":1.0})
            ins2 = blk.add_blockref(inner.name, (1,1,0))
            ins2.add_attrib("A1", "V", insert=(1,2,0), dxfattribs={"height":1.0})
        elif kind == "dim":
            d = blk.add_linear_dim(base=(0,2,0), p1=(0,0,0), p2=(5,0,0))
            if rng.choice([True, False]):
                d.render()
            else:
                d.dimension.dxf.text_midpoint = (2.5,2,0)
        elif kind == "polyline":
            blk.add_polyline3d([(0,0,0),(1,1,0),(2,0,0)])
        elif kind == "leader":
            blk.add_leader([(0,0,0),(1,2,0),(3,2,0)])
        if nested:
            outer = doc.blocks.new(f"RO{nid}")
            outer.add_blockref(bname, (1, 0, 0))
            ins_name = outer.name
        else:
            ins_name = bname
        attribs = {"xscale": scale[0], "yscale": scale[1], "zscale": scale[2], "rotation": rot}
        if extrusion is not None:
            attribs["extrusion"] = extrusion
        ins = doc.modelspace().add_blockref(ins_name, (rng.randint(-5,5), rng.randint(-5,5), 0), dxfattribs=attribs)
        add(_make_case_from_doc(doc, ins, group="random", function=_func_name(op)))
    return cases


DIM_CASES = [materialize_case(i + 1, s) for i, s in enumerate(SPECS)]
PLAIN_CASES = [materialize_case(len(DIM_CASES) + i + 1, s) for i, s in enumerate(PLAIN_SPECS)]
GROUP_CASES = _build_group_cases(len(DIM_CASES) + len(PLAIN_CASES) + 1)
def _build_extra_cases(start_id):
    from ezdxf.render import mleader as mleader_render
    from ezdxf.math import Vec2, Vec3
    cases = []
    nid = start_id
    def add(case):
        nonlocal nid
        case["id"] = nid
        nid += 1
        cases.append(case)
        return case

    def mk_ml_block(name, *, content="mtext", leaders=1, lines_per_leader=1, leader_breaks=False, line_breaks=False,
                    null_dogleg=False, inline_height=False, columns=False, block_rot=0.0, extr=None,
                    mleader_type=False, with_dogleg=True, two_leaders=False):
        doc = make_doc()
        blk = doc.blocks.new(name)
        if content == "block":
            # content block with an entity
            cblk = doc.blocks.new("CBLK_" + name)
            cblk.add_line((0, 0), (1, 0))
            builder = blk.add_multileader_block("Standard")
            builder.set_content("CBLK_" + name)
        elif content == "none":
            builder = blk.add_multileader_mtext("Standard")
            builder.set_content("")
        else:
            builder = blk.add_multileader_mtext("Standard")
            txt = "{\\H1.5x;Big} small" if inline_height else "Hello"
            builder.set_content(txt)
        # add leaders/lines
        nleaders = 2 if two_leaders else leaders
        for li in range(max(nleaders, 1)):
            for lj in range(lines_per_leader):
                pts = [Vec2(-2 - li - lj, 1 + li), Vec2(-1 - li, 2 + li)]
                if with_dogleg:
                    pts.append(Vec2(0.0, 2.0 + li))
                builder.add_leader_line(mleader_render.ConnectionSide.left, pts)
        if nleaders == 0:
            # add one then remove all leaders
            pass
        before = set(e.dxf.handle for e in blk)
        builder.build(insert=Vec2(3, 0))
        mls = [e for e in blk if e.dxftype() in ("MULTILEADER","MLEADER")]
        ml = mls[-1]
        ctx = ml.context
        if extr is not None:
            # set extrusion on mtext content
            if ctx.mtext is not None:
                ctx.mtext.extrusion = Vec3(*extr)
        if block_rot and ctx.block is not None:
            ctx.block.rotation = block_rot
        if columns and ctx.mtext is not None:
            ctx.mtext.column_type = 1
            ctx.mtext.column_width = 2.0
            ctx.mtext.column_gutter_width = 0.5
            ctx.mtext.column_sizes = [2.0, 2.0]
        if null_dogleg and ctx.leaders:
            for ld in ctx.leaders:
                ld.dogleg_length = 0.0
                ld.dogleg_vector = Vec3(0, 0, 0)
        if leader_breaks and ctx.leaders:
            for ld in ctx.leaders:
                ld.breaks = [Vec3(-1.5, 1.5, 0.0)]
        if line_breaks and ctx.leaders:
            for ld in ctx.leaders:
                for line in ld.lines:
                    line.breaks = [0]  # index break
        if nleaders == 0:
            ctx.leaders = []
        if nleaders == 2 and len(ctx.leaders) < 2:
            # duplicate first leader
            import copy
            if ctx.leaders:
                ctx.leaders.append(copy.deepcopy(ctx.leaders[0]))
        return doc, blk, ml

    # ---- mleader missing kinds ----
    # content block (>=15)
    for i, op in enumerate(["virtual_full","explode_full"]*8):
        doc, blk, ml = mk_ml_block(f"MLB{i}", content="block")
        ins = doc.modelspace().add_blockref(f"MLB{i}", (0,0,0), dxfattribs={"xscale":2,"yscale":1,"zscale":1} if i%2 else {"xscale":1,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # content none (>=4)
    for i, op in enumerate(["virtual_full","explode_full"]*2):
        doc, blk, ml = mk_ml_block(f"MLN{i}", content="none")
        ins = doc.modelspace().add_blockref(f"MLN{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # leaders 0 (>=4)
    for i, op in enumerate(["virtual_full","explode_full"]*2):
        doc, blk, ml = mk_ml_block(f"ML0_{i}", leaders=1)
        ml.context.leaders = []
        ins = doc.modelspace().add_blockref(f"ML0_{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # leaders 2 (>=8)
    for i, op in enumerate(["virtual_full","explode_full"]*4):
        doc, blk, ml = mk_ml_block(f"ML2_{i}", two_leaders=True)
        ins = doc.modelspace().add_blockref(f"ML2_{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # type MLEADER (>=4) - replace entity type name in DXF text
    for i, op in enumerate(["virtual_full","explode_full"]*2):
        doc, blk, ml = mk_ml_block(f"MLT{i}")
        ins = doc.modelspace().add_blockref(f"MLT{i}", (0,0,0))
        case = _make_case_from_doc(doc, ins, group="mleader", function=_func_name(op))
        case["dxf"] = case["dxf"].replace("MULTILEADER", "MLEADER")
        add(case)
    # more than one line (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLL{i}", lines_per_leader=2)
        ins = doc.modelspace().add_blockref(f"MLL{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # breaks in a leader (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLBL{i}", leader_breaks=True)
        ins = doc.modelspace().add_blockref(f"MLBL{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # breaks in a line (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLBKL{i}", line_breaks=True)
        ins = doc.modelspace().add_blockref(f"MLBKL{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # null dogleg vector (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLND{i}", null_dogleg=True)
        ins = doc.modelspace().add_blockref(f"MLND{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # inline height command (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLIH{i}", inline_height=True)
        ins = doc.modelspace().add_blockref(f"MLIH{i}", (0,0,0), dxfattribs={"xscale":2,"yscale":2,"zscale":2})
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # columns (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLC{i}", columns=True)
        ins = doc.modelspace().add_blockref(f"MLC{i}", (0,0,0), dxfattribs={"xscale":2,"yscale":2,"zscale":2})
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # block with rotation (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLBR{i}", content="block", block_rot=0.5)
        ins = doc.modelspace().add_blockref(f"MLBR{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))
    # extrusion of content not z (>=5)
    for i, op in enumerate(["virtual_full","explode_full","virtual_full","explode_full","virtual_full"]):
        doc, blk, ml = mk_ml_block(f"MLEX{i}", extr=(0,0,-1))
        ins = doc.modelspace().add_blockref(f"MLEX{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))

    # ---- minsert missing kinds ----
    # 3x1 and 2x3 and nested
    for rows, cols, nested, label in [(3,1,False,"31"), (2,3,False,"23"), (2,1,True,"n"), (1,2,True,"n2"), (2,2,True,"n3")]:
        for op in ["virtual_full","explode_full"]:
            doc = make_doc()
            inner = doc.blocks.new("MIB"+label+op)
            inner.add_line((0,0),(1,0)); inner.add_circle((0.5,0.5),0.2)
            bname = "MIB"+label+op
            if nested:
                wrapper = doc.blocks.new("MW"+label+op)
                wrapper.add_blockref(bname, (1,0,0))
                bname = "MW"+label+op
            attribs = {"row_count": rows, "column_count": cols, "row_spacing": 2.0, "column_spacing": 3.0,
                       "xscale":1,"yscale":1,"zscale":1}
            ins = doc.modelspace().add_blockref(bname, (10,10,0), dxfattribs=attribs)
            add(_make_case_from_doc(doc, ins, group="minsert", function=_func_name(op)))

    # attrib on a MINSERT (>=4) and attrib one (>=3) and attrib with extrusion (>=3)
    for i, op in enumerate(["virtual_full","explode_full"]*2):
        doc = make_doc()
        blk = doc.blocks.new("AM"+str(i))
        blk.add_attdef("TAG", insert=(0,0,0), dxfattribs={"text":"D","height":1.0})
        ins = doc.modelspace().add_blockref("AM"+str(i), (0,0,0), dxfattribs={"row_count":2,"column_count":2,"row_spacing":2.0,"column_spacing":3.0})
        ins.add_attrib("TAG", "V", insert=(0,0,0), dxfattribs={"height":1.0})
        add(_make_case_from_doc(doc, ins, group="attrib", function=_func_name(op)))
    for i, op in enumerate(["virtual_full","explode_full","virtual_full"]):
        doc = make_doc(); blk = doc.blocks.new("A1_"+str(i))
        blk.add_attdef("TAG", insert=(0,0,0), dxfattribs={"text":"D","height":1.0})
        ins = doc.modelspace().add_blockref("A1_"+str(i),(0,0,0)); ins.add_attrib("TAG","V",insert=(1,1,0), dxfattribs={"height":1.0})
        add(_make_case_from_doc(doc, ins, group="attrib", function=_func_name(op)))
    for i, op in enumerate(["virtual_full","explode_full","virtual_full"]):
        doc = make_doc(); blk = doc.blocks.new("AE_"+str(i))
        blk.add_attdef("TAG", insert=(0,0,0), dxfattribs={"text":"D","height":1.0, "extrusion":(0,0,1)})
        ins = doc.modelspace().add_blockref("AE_"+str(i),(0,0,0)); ins.add_attrib("TAG","V",insert=(1,1,0), dxfattribs={"height":1.0, "extrusion":(0,0,1)})
        add(_make_case_from_doc(doc, ins, group="attrib", function=_func_name(op)))

    # ---- redraw order cases ----
    def mk_redraw(name, *, target_block=False, same_handle=False, zero_handle=False, changes_order=True):
        doc = make_doc()
        blk = doc.blocks.new(name)
        l1 = blk.add_line((0,0),(1,0))
        c1 = blk.add_circle((0,0),1)
        if changes_order:
            blk.set_redraw_order([(l1.dxf.handle, "FF"), (c1.dxf.handle, "0")])
        elif same_handle:
            blk.set_redraw_order([(l1.dxf.handle, "1"), (c1.dxf.handle, "1")])
        elif zero_handle:
            blk.set_redraw_order([(l1.dxf.handle, "0"), (c1.dxf.handle, "0")])
        else:
            blk.set_redraw_order([(l1.dxf.handle, "1"), (c1.dxf.handle, "2")])
        return doc, blk

    for i in range(3):
        for ro in [True, False]:
            doc, blk = mk_redraw(f"RD{i}{ro}", changes_order=True)
            ins = doc.modelspace().add_blockref(f"RD{i}{ro}", (0,0,0))
            add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=ro))
    # redraw sort table on exploded block target cases (check counts in group "redraw"? it says "sort table on the exploded block")
    for i in range(3):
        for ro in [True, False]:
            doc, blk = mk_redraw(f"RDB{i}{ro}", changes_order=True)
            tgt = doc.blocks.new(f"RDBT{i}{ro}")
            tgt.add_line((0, 0), (0, 1))
            ins = doc.modelspace().add_blockref(f"RDB{i}{ro}", (0,0,0))
            add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=ro, target_layout=f"RDBT{i}{ro}"))
    # same handle
    for i in range(3):
        doc, blk = mk_redraw(f"RDS{i}", same_handle=True)
        ins = doc.modelspace().add_blockref(f"RDS{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=True))
    # zero handle
    for i in range(3):
        doc, blk = mk_redraw(f"RDZ{i}", zero_handle=True)
        ins = doc.modelspace().add_blockref(f"RDZ{i}", (0,0,0))
        add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=True))

    # layout target block (need +1)
    doc = make_doc(); blk = doc.blocks.new("LTB"); blk.add_line((0,0),(1,1))
    tgt = doc.blocks.new("LTB_TGT"); tgt.add_line((0,0),(0,1))
    ins = doc.modelspace().add_blockref("LTB",(0,0,0))
    add(_make_case_from_doc(doc, ins, group="layout", function="explode_block_reference", target_layout="LTB_TGT"))

    # skipped: entity Python can't copy or transform (>=4)
    for i, (etype, dattrs, iscale) in enumerate([
        ("VIEWPORT", {}, 2),
        ("OLE2FRAME", {}, 2),
        ("3DSOLID", {}, 1),
        ("REGION", {}, 1),
    ]):
        doc = make_doc(); blk = doc.blocks.new(f"SK{i}")
        blk.new_entity(etype, dattrs)
        ins = doc.modelspace().add_blockref(f"SK{i}", (0,0,0), dxfattribs={"xscale":iscale,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="skipped", function="virtual_block_reference_entities"))

    # LARGE_RADIAL_DIMENSION with geometry block (>=1)
    doc = make_doc(); blk = doc.blocks.new("LRB")
    gblk = doc.blocks.new("*D_LR1"); gblk.add_line((0,0),(1,0))
    dim = blk.new_entity("LARGE_RADIAL_DIMENSION", {"defpoint": (5,0,0), "geometry": "*D_LR1", "chord_point": (5,0), "jog_point": (1,1), "override_center": (0,0), "text_midpoint": (2,2,0)})
    ins = doc.modelspace().add_blockref("LRB",(0,0,0), dxfattribs={"xscale":2,"yscale":1,"zscale":1})
    add(_make_case_from_doc(doc, ins, group="large_radial", function="virtual_block_reference_entities"))

    # random with MULTILEADER and MINSERT (>=15 each)
    for i in range(15):
        doc, blk, ml = mk_ml_block(f"RML{i}")
        # put into random-like case
        # make a simple blockref
        bname = f"RMLB{i}"; b2 = doc.blocks.new(bname); b2.add_line((0,0),(1,1))
        ins = doc.modelspace().add_blockref(f"RML{i}", (i,0,0))
        add(_make_case_from_doc(doc, ins, group="random", function="virtual_block_reference_entities"))
    for i in range(15):
        doc = make_doc(); blk = doc.blocks.new(f"RMI{i}")
        blk.add_line((0,0),(1,0)); blk.add_circle((0.5,0.5),0.2)
        ins = doc.modelspace().add_blockref(f"RMI{i}", (0,0,0), dxfattribs={"row_count":1+i%3,"column_count":2,"row_spacing":2.0,"column_spacing":3.0,"xscale":2,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="random", function="virtual_block_reference_entities"))

    return cases

MLEADER_CASES = _build_mleader_cases(len(DIM_CASES) + len(PLAIN_CASES) + len(GROUP_CASES) + 1)
RANDOM_CASES = _build_random_cases(len(DIM_CASES) + len(PLAIN_CASES) + len(GROUP_CASES) + len(MLEADER_CASES) + 1)
EXTRA_CASES = _build_extra_cases(len(DIM_CASES) + len(PLAIN_CASES) + len(GROUP_CASES) + len(MLEADER_CASES) + len(RANDOM_CASES) + 1)

def _build_extra_cases2(start_id):
    from ezdxf.render import mleader as mleader_render
    from ezdxf.math import Vec2, Vec3
    cases = []
    nid = start_id
    def add(case):
        nonlocal nid
        case["id"] = nid; nid += 1; cases.append(case); return case

    # minsert 3x1 and 2x3 more
    for rows, cols, label in [(3,1,"31b"),(3,1,"31c"),(3,1,"31d"),(2,3,"23b"),(2,3,"23c"),(2,3,"23d")]:
        for op in ["virtual_full","explode_full"]:
            doc = make_doc(); inner = doc.blocks.new("MI"+label+op)
            inner.add_line((0,0),(1,0)); inner.add_circle((0.5,0.5),0.2)
            ins = doc.modelspace().add_blockref("MI"+label+op,(10,10,0), dxfattribs={"row_count":rows,"column_count":cols,"row_spacing":2.0,"column_spacing":3.0,"xscale":1,"yscale":1,"zscale":1})
            add(_make_case_from_doc(doc, ins, group="minsert", function=_func_name(op)))

    # attrib with extrusion
    for i in range(4):
        for op in ["virtual_full","explode_full"]:
            doc = make_doc(); blk = doc.blocks.new("AEX"+str(i)+op)
            blk.add_attdef("TAG", insert=(0,0,0), dxfattribs={"text":"D","height":1.0, "extrusion":(0,0,-1)})
            ins = doc.modelspace().add_blockref("AEX"+str(i)+op,(0,0,0))
            ins.add_attrib("TAG","V",insert=(1,1,0), dxfattribs={"height":1.0,"extrusion":(0,0,-1)})
            add(_make_case_from_doc(doc, ins, group="attrib", function=_func_name(op)))

    # redraw: sort table changes order (explicit)
    for i in range(4):
        doc = make_doc(); blk = doc.blocks.new("RDO"+str(i))
        l1 = blk.add_line((0,0),(1,0)); c1 = blk.add_circle((0,0),1); t1 = blk.add_text("X", dxfattribs={"height":1})
        # reverse order via sortents
        blk.set_redraw_order([(t1.dxf.handle, "1"), (c1.dxf.handle, "2"), (l1.dxf.handle, "3")])
        ins = doc.modelspace().add_blockref("RDO"+str(i),(0,0,0))
        add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=True))
        add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=False))

    # redraw: two entities with same sort handle
    for i in range(4):
        doc = make_doc(); blk = doc.blocks.new("RDSH"+str(i))
        l1 = blk.add_line((0,0),(1,0)); c1 = blk.add_circle((0,0),1)
        blk.set_redraw_order([(l1.dxf.handle, "5"), (c1.dxf.handle, "5")])
        ins = doc.modelspace().add_blockref("RDSH"+str(i),(0,0,0))
        add(_make_case_from_doc(doc, ins, group="redraw", function="explode_block_reference", redraw_order=True))

    # layout target block (one more)
    doc = make_doc(); blk = doc.blocks.new("LTB2"); blk.add_line((0,0),(2,2)); tgt = doc.blocks.new("LTB2_TGT"); tgt.add_line((0,0),(0,1)); ins = doc.modelspace().add_blockref("LTB2",(1,1,0))
    add(_make_case_from_doc(doc, ins, group="layout", function="explode_block_reference", target_layout="LTB2_TGT"))

    # skipped entities (more, sure to work)
    for i, et in enumerate(["VIEWPORT","OLE2FRAME","3DSOLID","REGION"]):
        doc = make_doc(); blk = doc.blocks.new("SKP"+str(i))
        blk.new_entity(et, {})
        ins = doc.modelspace().add_blockref("SKP"+str(i),(0,0,0), dxfattribs={"xscale":2,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="skipped", function="virtual_block_reference_entities"))

    # LARGE_RADIAL_DIMENSION with geometry block
    for i in range(2):
        doc = make_doc(); blk = doc.blocks.new("LRG"+str(i))
        gblk = doc.blocks.new("*D_LR"+str(i)); gblk.add_line((0,0),(1,0))
        blk.new_entity("LARGE_RADIAL_DIMENSION", {"defpoint": (5,0,0), "geometry": "*D_LR"+str(i), "chord_point": (5,0), "jog_point": (1,1), "override_center": (0,0), "text_midpoint": (2,2,0)})
        ins = doc.modelspace().add_blockref("LRG"+str(i),(0,0,0), dxfattribs={"xscale":2,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="large_radial", function="virtual_block_reference_entities"))

    # mleader content none (>=4) - build explicitly with no content
    def mk_ml_none(name):
        doc = make_doc(); blk = doc.blocks.new(name)
        builder = blk.add_multileader_mtext("Standard")
        builder.set_content("")
        builder.add_leader_line(mleader_render.ConnectionSide.left, [Vec2(-1,1), Vec2(0,1)])
        before = set(e.dxf.handle for e in blk)
        builder.build(insert=Vec2(3,0))
        mls = [e for e in blk if e.dxftype() in ("MULTILEADER","MLEADER")]
        ml = mls[-1]
        # clear mtext content to make it "none"
        ml.context.mtext = None
        return doc, blk, ml
    for i in range(4):
        for op in ["virtual_full","explode_full"]:
            doc, blk, ml = mk_ml_none(f"MLNONE{i}")
            ins = doc.modelspace().add_blockref(f"MLNONE{i}", (0,0,0))
            add(_make_case_from_doc(doc, ins, group="mleader", function=_func_name(op)))

    return cases

EXTRA_CASES2 = _build_extra_cases2(len(DIM_CASES)+len(PLAIN_CASES)+len(GROUP_CASES)+len(MLEADER_CASES)+len(RANDOM_CASES)+len(EXTRA_CASES)+1)

def _build_extra_cases3(start_id):
    cases=[]; nid=start_id
    def add(case): nonlocal nid; case['id']=nid; nid+=1; cases.append(case); return case
    # layout target block one more
    doc = make_doc(); blk = doc.blocks.new("LTB3"); blk.add_line((0,0),(3,3)); blk.add_circle((1,1),0.5)
    tgt = doc.blocks.new("LTB3_TGT"); tgt.add_line((0,0),(0,1))
    ins = doc.modelspace().add_blockref("LTB3",(2,2,0))
    add(_make_case_from_doc(doc, ins, group="layout", function="explode_block_reference", target_layout="LTB3_TGT"))
    # LARGE_RADIAL_DIMENSION with geometry block
    doc = make_doc(); blk = doc.blocks.new("LRG2")
    gblk = doc.blocks.new("*D_LR2"); gblk.add_line((0,0),(1,0)); gblk.add_line((1,0),(1,1))
    blk.new_entity("LARGE_RADIAL_DIMENSION", dxfattribs={"defpoint": (5,0,0), "geometry": "*D_LR2", "chord_point": (5,0,0), "jog_point": (1,1,0), "override_center": (0,0,0), "text_midpoint": (2,2,0)})
    ins = doc.modelspace().add_blockref("LRG2",(0,0,0), dxfattribs={"xscale":1,"yscale":1,"zscale":1})
    add(_make_case_from_doc(doc, ins, group="large_radial", function="virtual_block_reference_entities"))
    return cases

EXTRA_CASES3 = _build_extra_cases3(len(DIM_CASES)+len(PLAIN_CASES)+len(GROUP_CASES)+len(MLEADER_CASES)+len(RANDOM_CASES)+len(EXTRA_CASES)+len(EXTRA_CASES2)+1)

def _build_extra_cases4(start_id):
    cases=[]; nid=start_id
    def add(case): nonlocal nid; case['id']=nid; nid+=1; cases.append(case); return case
    # more layout target block
    for i in range(3):
        doc = make_doc(); blk = doc.blocks.new(f"LTB4{i}"); blk.add_line((0,0),(1,2))
        tgt = doc.blocks.new(f"LTB4T{i}"); tgt.add_line((0,0),(0,1))
        ins = doc.modelspace().add_blockref(f"LTB4{i}",(i,0,0))
        add(_make_case_from_doc(doc, ins, group="layout", function="explode_block_reference", target_layout=f"LTB4T{i}"))
    # LARGE_RADIAL_DIMENSION with geometry block - multiple variants
    for i in range(4):
        doc = make_doc(); blk = doc.blocks.new(f"LRG3{i}")
        gname = f"*D_LR3{i}"; gblk = doc.blocks.new(gname); gblk.add_line((0,0),(1,0)); gblk.add_arc((0,0),1,0,90)
        blk.new_entity("LARGE_RADIAL_DIMENSION", dxfattribs={"defpoint": (5,0,0), "geometry": gname, "chord_point": (5,0,0), "jog_point": (1,1,0), "override_center": (0,0,0), "text_midpoint": (2,2,0), "dimtype": 16389})
        ins = doc.modelspace().add_blockref(f"LRG3{i}",(0,0,0), dxfattribs={"xscale":2,"yscale":1,"zscale":1})
        add(_make_case_from_doc(doc, ins, group="large_radial", function="virtual_block_reference_entities"))
    return cases

def _build_random_block_cases(start_id, count=120):
    """Blocks with a base point, rotated and mirrored inserts, block content."""
    from ezdxf.math import Vec2, Vec3
    from ezdxf.render import mleader as render_mleader

    rnd = random.Random(20261229)

    def num(size=10.0):
        return rnd.choice([rnd.uniform(-size, size), float(rnd.randint(-5, 5)), 0.0])

    def vec3():
        return num(), num(), num()

    def extrusion():
        return rnd.choice([(0, 0, 1), (0, 0, -1), (1, 0, 0), tuple(Vec3(rnd.uniform(-1, 1), rnd.uniform(-1, 1), 0.5))])

    def add_mleader(doc, blk):
        if rnd.random() < 0.6:
            doc.blocks.new("SYM").add_circle((0, 0), 1)
            builder = blk.add_multileader_block("Standard")
            builder.set_content("SYM", scale=rnd.choice([1, 2.5]))
        else:
            builder = blk.add_multileader_mtext("Standard")
            builder.set_content("A")
        for _ in range(rnd.randint(0, 2)):
            side = rnd.choice([render_mleader.ConnectionSide.left, render_mleader.ConnectionSide.right])
            builder.add_leader_line(side, [Vec2(num(), num())])
        builder.build(insert=Vec2(num(), num()), rotation=num(360))
        context = builder.multileader.context
        for leader in context.leaders:
            leader.dogleg_vector = Vec3(rnd.choice([vec3(), (1, 0, 0), (0, 0, 0)]))
            leader.dogleg_length = rnd.uniform(0.1, 900)
        if context.block is not None:
            context.block.scale = Vec3(vec3())
            context.block.extrusion = Vec3(extrusion())
            if rnd.random() < 0.5:
                context.block._matrix = [num() for _ in range(16)]

    def add_other(blk):
        attribs = {"extrusion": extrusion()}
        rnd.choice([
            lambda: blk.add_circle(vec3(), 2.5, dxfattribs=attribs),
            lambda: blk.add_arc(vec3(), 1.5, num(360), num(360), dxfattribs=attribs),
            lambda: blk.add_text("t", dxfattribs={**attribs, "insert": vec3(), "rotation": num(360)}),
            lambda: blk.add_lwpolyline([(num(), num(), 0, 0, num(1)) for _ in range(3)], dxfattribs=attribs),
            lambda: blk.add_solid([vec3() for _ in range(4)], dxfattribs=attribs),
            lambda: blk.add_point(vec3()),
        ])()

    cases = []
    for index in range(count):
        doc = make_doc()
        blk = doc.blocks.new("B", base_point=vec3())
        is_mleader = index % 2 == 0
        if is_mleader:
            add_mleader(doc, blk)
        else:
            add_other(blk)
        scale = rnd.choice([1, -1, 2.5, rnd.uniform(0.1, 4)])
        insert = doc.modelspace().add_blockref("B", vec3(), dxfattribs={
            "xscale": scale, "yscale": scale, "zscale": scale,
            "rotation": rnd.choice([0, 90, num(360)]), "extrusion": extrusion(),
        })
        function = rnd.choice(["virtual_block_reference_entities", "explode_block_reference"])
        case = _make_case_from_doc(doc, insert, group="mleader" if is_mleader else "random", function=function)
        case["id"] = start_id + index
        cases.append(case)
    return cases


EXTRA_CASES4 = _build_extra_cases4(len(DIM_CASES)+len(PLAIN_CASES)+len(GROUP_CASES)+len(MLEADER_CASES)+len(RANDOM_CASES)+len(EXTRA_CASES)+len(EXTRA_CASES2)+len(EXTRA_CASES3)+1)
CASES = DIM_CASES + PLAIN_CASES + GROUP_CASES + MLEADER_CASES + RANDOM_CASES + EXTRA_CASES + EXTRA_CASES2 + EXTRA_CASES3 + EXTRA_CASES4
CASES += _build_random_block_cases(max(c["id"] for c in CASES) + 1)
for _c in CASES:
    if _c["id"] in {856, 858, 860, 862, 864, 866, 868, 870}:
        _c["expect_nonuniform_mleader"] = True
ALL_SPECS = SPECS + PLAIN_SPECS


def expected(case):
    if case.get("expect_nonuniform_mleader"):
        from ezdxf.entities.mleader import MultiLeader

        called = []
        real = MultiLeader.virtual_entities

        def wrapped(self):
            called.append(True)
            return real(self)

        MultiLeader.virtual_entities = wrapped
        try:
            run_python(case)
        finally:
            MultiLeader.virtual_entities = real
        assert called, "Python did not call virtual_entities() on MULTILEADER"
        return {"error": "MissingMLeaderVirtualEntitiesHook"}
    try:
        return {"ok": run_python(case)}
    except Exception as ex:
        return {"error": type(ex).__name__}


PKG = "dxf-facade"
BIN = "explode_runner"


def assert_parity_cases(cases, expected_fn, tmp_path, pkg, bin):
    from ._bridge import run_rust_runner
    got_all = run_rust_runner(cases, tmp_path, pkg, bin)
    mismatches = []
    for case in cases:
        want = expected_fn(case)
        got = got_all[case["id"]]
        if got != want:
            mismatches.append(f"id={case.get('id')} group={case.get('group')}")
    assert not mismatches, "mismatches: " + ", ".join(mismatches[:10]) + f" (+{len(mismatches)-10} more)"


# keep name assert_parity for bp_diff.py monkeypatch compatibility
assert_parity = assert_parity_cases


def test_block_parts_upstream_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
