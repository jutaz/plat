# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DIMENSION/ARC_DIMENSION inside block references (upstream 5e3dc6c95).

Document-level cases modeled on test_explode_doc_parity.py steps.
"""

from __future__ import annotations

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
    return out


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
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "rotation": 30, "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1, "extrusion": [0, 0, -1]}, "op": op, "render": True, "nested": False, "extrusion": (0, 0, -1), "with_midpoint": False})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": True, "extrusion": None, "with_midpoint": False})
for sname, scale in scales[:3]:
    for op in ["virtual_full", "explode_full"]:
        SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": False})
for sname, scale in scales:
    for op in ["virtual_full", "explode_full"]:
        SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True})

# unrendered dimension types without parts (no geometry block)
for kind in ["linear", "aligned", "radius", "diameter"]:
    for sname, scale in [("uniform", {"xscale": 1, "yscale": 1, "zscale": 1}), ("nonuniform", {"xscale": 2, "yscale": 1, "zscale": 1})]:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True})
# nested unrendered
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], "xscale": 1, "yscale": 1, "zscale": 1}, "op": op, "render": False, "nested": True, "extrusion": None, "with_midpoint": True})
    SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": False, "nested": True, "extrusion": None, "with_midpoint": True})

# bp5-style cases: all dim kinds, 5 scalings, flat+nested, virtual+explode, unrendered with midpoint
for kind in ["linear","aligned","radius","diameter","angular","arc","ordinate","ordinate_y"]:
    for sname, scale in scales:
        for nested in [False, True]:
            for op in ["virtual_full", "explode_full"]:
                SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": nested, "extrusion": None, "with_midpoint": True})

# extra rendered/unrendered combinations
for kind in ["linear","aligned","radius","diameter","angular","arc"]:
    for sname, scale in [("mirror_y", {"xscale": 1, "yscale": -1, "zscale": 1}), ("mirror_xy", {"xscale": -1, "yscale": -1, "zscale": 1})]:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": False, "extrusion": None, "with_midpoint": False})
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None, "with_midpoint": True})
# rendered nested
for kind in ["linear","angular","radius"]:
    for sname, scale in scales:
        for op in ["virtual_full", "explode_full"]:
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": True, "extrusion": None, "with_midpoint": False})




def materialize_case(i, spec):
    doc = make_doc()
    dim_holder = "INNER" if spec["nested"] else "B"
    blk = doc.blocks.new(dim_holder)
    if spec["render"]:
        dim = _add_rendered_dim(blk, spec["kind"], extrusion=spec["extrusion"])
        geom_name = dim.dxf.geometry
        geom_ents = [dump(e) for e in doc.blocks.get(geom_name)]
    else:
        dim = _add_unrendered_dim(blk, kind=spec["kind"], with_midpoint=spec["with_midpoint"])
        geom_name = None
        geom_ents = []
    dim_dump = dump(dim)

    steps = []
    steps.extend(_arrow_block_steps(doc))
    if geom_name:
        steps.append({"op": "block_raw", "name": geom_name, "entities": geom_ents})
    steps.append({"op": "block_raw", "name": dim_holder, "entities": [dim_dump]})
    if spec["nested"]:
        steps.append({"op": "block_raw", "name": "B", "entities": [{"type": "INSERT", "attribs": {"name": "INNER", "insert": [2, 0, 0]}}]})
    steps.append({"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", **spec["insert"]}})
    steps.append({"op": spec["op"], "ref": "r"})
    return {"id": i, "version": "R2010", "setup": True, "steps": steps}


def _run_expected(spec):
    doc = make_doc()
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
    ins = doc.modelspace().add_blockref("B", ins_attribs.pop("insert", (0, 0, 0)), dxfattribs=ins_attribs)
    skipped = []

    def on_skip(ent, reason):
        skipped.append([ent.dxftype(), str(reason)])

    if spec["op"] == "virtual_full":
        ents = list(ezdxf.explode.virtual_block_reference_entities(ins, skipped_entity_callback=on_skip))
        return {"entities": [dump(e) for e in ents], "skipped": skipped}
    ents = list(ezdxf.explode.virtual_block_reference_entities(ins, skipped_entity_callback=on_skip))
    # perform actual explode for side effects (geometry block creation) but compare same entity content
    ins2_attribs = dict(spec["insert"])
    ins2 = doc.modelspace().add_blockref("B", ins2_attribs.pop("insert", (0, 0, 0)), dxfattribs=ins2_attribs)
    exploded = list(ins2.explode())
    return {"entities": [dump(e) for e in exploded], "skipped": skipped}


def _plain_block_cases(start_id):
    cases = []
    specs = []
    # LWPOLYLINE with bulges and widths
    specs.append(("lwpoly", {"insert": [10, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1}))
    specs.append(("lwpoly", {"insert": [0, 5, 0], "xscale": 1, "yscale": 1, "zscale": 1}))
    # MTEXT
    specs.append(("mtext", {"insert": [3, 4, 0], "xscale": 2, "yscale": 2, "zscale": 2}))
    # SPLINE
    specs.append(("spline", {"insert": [1, 2, 0], "xscale": 2, "yscale": 1, "zscale": 1}))
    # POLYLINE
    specs.append(("polyline", {"insert": [0, 0, 0], "xscale": 2, "yscale": 2, "zscale": 2}))
    # HATCH
    specs.append(("hatch", {"insert": [5, 5, 0], "xscale": 2, "yscale": 2, "zscale": 2}))
    # MESH
    specs.append(("mesh", {"insert": [1, 1, 0], "xscale": 2, "yscale": 2, "zscale": 2}))
    # LEADER
    specs.append(("leader", {"insert": [2, 2, 0], "xscale": 2, "yscale": 1, "zscale": 1}))
    # INSERT with ATTRIBs
    specs.append(("insert_attrib", {"insert": [7, 3, 0], "xscale": 1, "yscale": 1, "zscale": 1}))
    for i, (kind, ins) in enumerate(specs, start_id):
        for op in ["virtual_full", "explode_full"]:
            cases.append((i * 2 - (2 - (0 if op == "virtual_full" else 1)), {"plain": kind, "insert": ins, "op": op}))
    # rebuild ids sequentially
    out = []
    nid = start_id
    for kind, ins in specs:
        for op in ["virtual_full", "explode_full"]:
            out.append((nid, {"plain": kind, "insert": ins, "op": op}))
            nid += 1
    return out


def _build_plain(doc, kind):
    blk = doc.blocks.new("P")
    if kind == "lwpoly":
        e = blk.add_lwpolyline([(0, 0, 0.2, 0.1, 0.05), (3, 0, 0.0, 0.2, 0.1), (3, 2, -0.3, 0.15, 0.0), (0, 2, 0.0, 0.1, 0.2)], format="xyseb")
        e.closed = True
        return [dump(e)]
    if kind == "mtext":
        e = blk.add_mtext("Hello\\PWorld", dxfattribs={"char_height": 0.5, "width": 4.0, "insert": (1, 1, 0)})
        return [dump(e)]
    if kind == "mtext_rotated":
        e = blk.add_mtext("Hello", dxfattribs={"char_height": 0.5, "insert": (1, 1, 0), "rotation": 30.0})
        return [dump(e)]
    if kind == "spline":
        fit = [(0, 0, 0), (1, 2, 0), (3, 2, 0), (4, 0, 0)]
        e = blk.add_spline(fit_points=fit)
        return [dump(e)]
    if kind == "polyline":
        e = blk.add_polyline3d([(0, 0, 0), (1, 1, 1), (2, 0, 0), (3, 1, 0)])
        return [dump(e)]
    if kind == "hatch":
        h = blk.add_hatch(color=2)
        h.paths.add_polyline_path([(0, 0), (2, 0), (2, 1), (0, 1)], is_closed=True)
        return [dump(h)]
    if kind == "mesh":
        m = blk.add_mesh()
        m.dxf.subdivision_levels = 0
        m.vertices = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
        m.faces = [(0, 1, 2, 3)]
        return [dump(m)]
    if kind == "leader":
        l = blk.add_leader([(0, 0, 0), (1, 2, 0), (3, 2, 0)])
        return [dump(l)]
    if kind == "insert_attrib":
        inner = doc.blocks.new("INNERP")
        inner.add_attdef("TAG1", insert=(0, 0, 0), dxfattribs={"text": "DEF1", "height": 1.0})
        ins = blk.add_blockref("INNERP", (1, 1, 0))
        ins.add_attrib("TAG1", "VAL1", insert=(1, 2, 0), dxfattribs={"height": 1.0})
        return [dump(ins)]
    raise ValueError(kind)


def _materialize_plain(i, spec):
    doc = make_doc()
    ents = _build_plain(doc, spec["plain"])
    # also include nested inner block if present
    steps = []
    if spec["plain"] == "insert_attrib":
        inner = doc.blocks.get("INNERP")
        steps.append({"op": "block_raw", "name": "INNERP", "entities": [dump(e) for e in inner]})
    steps.append({"op": "block_raw", "name": "P", "entities": ents})
    steps.append({"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "P", **spec["insert"]}})
    steps.append({"op": spec["op"], "ref": "r"})
    return {"id": i, "version": "R2010", "setup": True, "steps": steps, "plain": spec["plain"], "insert": spec["insert"], "op_name": spec["op"]}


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
            PLAIN_SPECS.append({"plain": kind, "insert": ins, "op": op})


DIM_CASES = [materialize_case(i + 1, s) for i, s in enumerate(SPECS)]
PLAIN_CASES = []
for j, spec in enumerate(PLAIN_SPECS, len(DIM_CASES) + 1):
    PLAIN_CASES.append(_materialize_plain(j, spec))
def _custom_cases(start_id):
    cases = []
    nid = start_id

    # MINSERT grid, no rotation
    doc = make_doc()
    blk = doc.blocks.new("B")
    blk.add_line((0, 0), (1, 0))
    steps = [
        {"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc.blocks.get("B")]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", "insert": [0, 0, 0], "row_count": 2, "column_count": 3, "row_spacing": 2.0, "column_spacing": 5.0}},
        {"op": "explode_full", "ref": "r"},
        {"op": "layout_dump", "name": "*Model_Space"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "minsert_plain"})
    nid += 1

    # MINSERT with rotation and non-uniform scaling
    doc = make_doc()
    blk = doc.blocks.new("B")
    blk.add_line((0, 0), (1, 0))
    steps = [
        {"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc.blocks.get("B")]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", "insert": [10, 0, 0], "rotation": 30, "xscale": 2, "yscale": 1, "zscale": 1, "row_count": 2, "column_count": 2, "row_spacing": 3.0, "column_spacing": 4.0}},
        {"op": "explode_full", "ref": "r"},
        {"op": "layout_dump", "name": "*Model_Space"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "minsert_rot_scale"})
    nid += 1

    # INSERT with visible, invisible and rotated ATTRIBs
    doc = make_doc()
    blk = doc.blocks.new("B")
    blk.add_line((0, 0), (1, 0))
    blk.add_attdef("T1", insert=(0, 1, 0), dxfattribs={"text": "DEF1", "height": 1.0})
    ins = doc.modelspace().add_blockref("B", (5, 5, 0))
    ins.add_attrib("T1", "VIS", insert=(5, 6, 0), dxfattribs={"height": 1.0})
    ins.add_attrib("T2", "HID", insert=(5, 7, 0), dxfattribs={"height": 1.0, "flags": 1, "rotation": 45})
    ins.add_attrib("T3", "ROT", insert=(5, 8, 0), dxfattribs={"height": 2.0, "rotation": 90})
    # build step with attrib_entities
    ins_dump = dump(ins)
    steps = [
        {"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc.blocks.get("B")]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": ins_dump["attribs"], "attrib_entities": ins_dump.get("attrib_entities", [])},
        {"op": "explode_full", "ref": "r"},
        {"op": "layout_dump", "name": "*Model_Space"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "attribs"})
    nid += 1

    # MINSERT with ATTRIBs together
    doc = make_doc()
    blk = doc.blocks.new("B")
    blk.add_line((0, 0), (1, 0))
    ins = doc.modelspace().add_blockref("B", (0, 0, 0), dxfattribs={"row_count": 2, "column_count": 2, "row_spacing": 2.0, "column_spacing": 3.0})
    ins.add_attrib("T1", "V1", insert=(0, 1, 0), dxfattribs={"height": 1.0})
    ins_dump = dump(ins)
    steps = [
        {"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc.blocks.get("B")]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": ins_dump["attribs"], "attrib_entities": ins_dump.get("attrib_entities", [])},
        {"op": "explode_full", "ref": "r"},
        {"op": "layout_dump", "name": "*Model_Space"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "minsert_attribs"})
    nid += 1

    # redraw_order and another target layout than the one of the INSERT
    doc = make_doc()
    blk = doc.blocks.new("B")
    blk.add_line((0, 0), (1, 0))
    blk.add_circle((2, 0), radius=1)
    steps = [
        {"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc.blocks.get("B")]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", "insert": [0, 0, 0]}},
        {"op": "explode_full", "ref": "r", "target_layout": "*Paper_Space", "redraw_order": True},
        {"op": "layout_dump", "name": "*Model_Space"},
        {"op": "layout_dump", "name": "*Paper_Space"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "target_layout_redraw"})
    nid += 1

    # MULTILEADER in a block that isn't used, insert of another block
    doc = make_doc()
    steps = [
        {"op": "block_raw", "name": "OTHER", "entities": [{"type": "MULTILEADER", "attribs": {}}]},
        {"op": "block_raw", "name": "B", "entities": [{"type": "LINE", "attribs": {"start": [0, 0, 0], "end": [1, 0, 0]}}]},
        {"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", "insert": [1, 1, 0], "xscale": 1}},
        {"op": "virtual_full", "ref": "r"},
    ]
    cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": "mleader_unused"})
    nid += 1

    # nested INSERT where only inner, only outer, and both scalings are non-uniform
    for inner_scale, outer_scale, name in [
        ((2,1,1),(1,1,1),"inner_nonuniform"),
        ((1,1,1),(2,1,1),"outer_nonuniform"),
        ((2,1,1),(2,1,1),"both_nonuniform"),
    ]:
        doc = make_doc()
        inner = doc.blocks.new("INNER")
        d = inner.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
        d.dimension.dxf.text_midpoint = (2.5, 2.0, 0.0)
        outer = doc.blocks.new("B")
        outer.add_blockref("INNER", (2, 0, 0), dxfattribs={"xscale": inner_scale[0], "yscale": inner_scale[1], "zscale": inner_scale[2]})
        steps = [
        ]
        # need arrow blocks and dim defs; easier to use materialize-like approach
        # dump both blocks
        doc2 = make_doc()
        inner = doc2.blocks.new("INNER")
        d = inner.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
        d.dimension.dxf.text_midpoint = (2.5, 2.0, 0.0)
        outer = doc2.blocks.new("B")
        outer.add_blockref("INNER", (2, 0, 0), dxfattribs={"xscale": inner_scale[0], "yscale": inner_scale[1], "zscale": inner_scale[2]})
        steps = []
        steps.extend(_arrow_block_steps(doc2))
        # include dim geometry block if any
        for bn in sorted(doc2.blocks.block_names()):
            if bn.startswith("*D"):
                block = doc2.blocks.get(bn)
                steps.append({"op": "block_raw", "name": block.name, "entities": [dump(e) for e in block]})
        steps.append({"op": "block_raw", "name": "INNER", "entities": [dump(e) for e in doc2.blocks.get("INNER")]})
        steps.append({"op": "block_raw", "name": "B", "entities": [dump(e) for e in doc2.blocks.get("B")]})
        steps.append({"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", "insert": [10, 20, 0], "xscale": outer_scale[0], "yscale": outer_scale[1], "zscale": outer_scale[2]}})
        steps.append({"op": "explode_full", "ref": "r"})
        steps.append({"op": "layout_dump", "name": "*Model_Space"})
        cases.append({"id": nid, "version": "R2010", "setup": True, "steps": steps, "custom": name})
        nid += 1

    return cases


CUSTOM_CASES = _custom_cases(len(DIM_CASES) + len(PLAIN_CASES) + 1)
CASES = DIM_CASES + PLAIN_CASES + CUSTOM_CASES
ALL_SPECS = SPECS + PLAIN_SPECS


def _run_expected_plain(spec):
    doc = make_doc()
    _build_plain(doc, spec["plain"])
    ins_attribs = dict(spec["insert"])
    ins = doc.modelspace().add_blockref("P", ins_attribs.pop("insert", (0, 0, 0)), dxfattribs=ins_attribs)
    skipped = []

    def on_skip(ent, reason):
        skipped.append([ent.dxftype(), str(reason)])

    if spec["op"] == "virtual_full":
        ents = list(ezdxf.explode.virtual_block_reference_entities(ins, skipped_entity_callback=on_skip))
    else:
        ents = list(ezdxf.explode.virtual_block_reference_entities(ins, skipped_entity_callback=on_skip))
        ins2_attribs = dict(spec["insert"])
        ins2 = doc.modelspace().add_blockref("P", ins2_attribs.pop("insert", (0, 0, 0)), dxfattribs=ins2_attribs)
        exploded = list(ins2.explode())
        return {"entities": [dump(e) for e in exploded], "skipped": skipped}
    return {"entities": [dump(e) for e in ents], "skipped": skipped}


def _run_custom_expected(case):
    doc = make_doc()
    names = {}
    out = []
    def rec(name):
        return doc.blocks.get(name).block_record
    for step in case["steps"]:
        op = step["op"]
        if op == "block_raw":
            blk = doc.blocks.new(step["name"])
            # entities are raw dumps; recreate via factories-like approach not available.
            # Instead rebuild by using ezdxf directly from the case-specific logic.
            out.append({"ok": None})
        elif op == "add_raw":
            out.append({"ok": None})
        elif op in ("virtual_full", "explode_full", "layout_dump"):
            out.append({"ok": None})
        else:
            out.append({"ok": None})
    return {"ok": out}


def _expected_custom(case):
    # Rebuild from the custom case id by recomputing.
    kind = case.get("custom")
    doc = make_doc()
    out = []
    if kind == "minsert_plain":
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        ins = doc.modelspace().add_blockref("B", (0, 0, 0), dxfattribs={"row_count": 2, "column_count": 3, "row_spacing": 2.0, "column_spacing": 5.0})
        out.append({"ok": None}); out.append({"ok": None})
        exploded = [dump(e) for e in ins.explode()]
        out.append({"ok": {"entities": exploded, "skipped": []}})
        out.append({"ok": [dump(e) for e in doc.modelspace()]})
        return {"ok": out}
    if kind == "minsert_rot_scale":
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        ins = doc.modelspace().add_blockref("B", (10, 0, 0), dxfattribs={"rotation": 30, "xscale": 2, "yscale": 1, "zscale": 1, "row_count": 2, "column_count": 2, "row_spacing": 3.0, "column_spacing": 4.0})
        out.append({"ok": None}); out.append({"ok": None})
        exploded = [dump(e) for e in ins.explode()]
        out.append({"ok": {"entities": exploded, "skipped": []}})
        out.append({"ok": [dump(e) for e in doc.modelspace()]})
        return {"ok": out}
    if kind == "attribs":
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        blk.add_attdef("T1", insert=(0, 1, 0), dxfattribs={"text": "DEF1", "height": 1.0})
        ins = doc.modelspace().add_blockref("B", (5, 5, 0))
        ins.add_attrib("T1", "VIS", insert=(5, 6, 0), dxfattribs={"height": 1.0})
        ins.add_attrib("T2", "HID", insert=(5, 7, 0), dxfattribs={"height": 1.0, "flags": 1, "rotation": 45})
        ins.add_attrib("T3", "ROT", insert=(5, 8, 0), dxfattribs={"height": 2.0, "rotation": 90})
        out.append({"ok": None}); out.append({"ok": None})
        exploded = [dump(e) for e in ins.explode()]
        out.append({"ok": {"entities": exploded, "skipped": []}})
        out.append({"ok": [dump(e) for e in doc.modelspace()]})
        return {"ok": out}
    if kind == "minsert_attribs":
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        ins = doc.modelspace().add_blockref("B", (0, 0, 0), dxfattribs={"row_count": 2, "column_count": 2, "row_spacing": 2.0, "column_spacing": 3.0})
        ins.add_attrib("T1", "V1", insert=(0, 1, 0), dxfattribs={"height": 1.0})
        out.append({"ok": None}); out.append({"ok": None})
        exploded = [dump(e) for e in ins.explode()]
        out.append({"ok": {"entities": exploded, "skipped": []}})
        out.append({"ok": [dump(e) for e in doc.modelspace()]})
        return {"ok": out}
    if kind == "target_layout_redraw":
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        blk.add_circle((2, 0), radius=1)
        ins = doc.modelspace().add_blockref("B", (0, 0, 0))
        out.append({"ok": None}); out.append({"ok": None})
        # explode to paperspace
        from ezdxf.explode import explode_block_reference as py_explode
        psp = doc.layout("Layout1")
        result = py_explode(ins, target_layout=psp, redraw_order=True)
        out.append({"ok": {"entities": [dump(e) for e in result], "skipped": []}})
        out.append({"ok": [dump(e) for e in doc.modelspace()]})
        out.append({"ok": [dump(e) for e in psp]})
        return {"ok": out}
    if kind == "mleader_unused":
        # build blocks as in case
        other = doc.blocks.new("OTHER")
        # can't easily add MULTILEADER in python here; just ensure virtual of B works
        # The case is: OTHER has MLEADER, explode B (LINE) - should be fine
        # We simulate expected as: block_raw, block_raw, add_raw, virtual_full result
        blk = doc.blocks.new("B")
        blk.add_line((0, 0), (1, 0))
        ins = doc.modelspace().add_blockref("B", (1, 1, 0))
        out.append({"ok": None}); out.append({"ok": None}); out.append({"ok": None})
        ents = list(ezdxf.explode.virtual_block_reference_entities(ins))
        out.append({"ok": {"entities": [dump(e) for e in ents], "skipped": []}})
        return {"ok": out}
    if kind in ("inner_nonuniform", "outer_nonuniform", "both_nonuniform"):
        mapping = {
            "inner_nonuniform": ((2,1,1),(1,1,1)),
            "outer_nonuniform": ((1,1,1),(2,1,1)),
            "both_nonuniform": ((2,1,1),(2,1,1)),
        }
        inner_scale, outer_scale = mapping[kind]
        inner = doc.blocks.new("INNER")
        d = inner.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
        d.dimension.dxf.text_midpoint = (2.5, 2.0, 0.0)
        outer = doc.blocks.new("B")
        outer.add_blockref("INNER", (2, 0, 0), dxfattribs={"xscale": inner_scale[0], "yscale": inner_scale[1], "zscale": inner_scale[2]})
        ins = doc.modelspace().add_blockref("B", (10, 20, 0), dxfattribs={"xscale": outer_scale[0], "yscale": outer_scale[1], "zscale": outer_scale[2]})
        # steps: arrow blocks, maybe geom, block_raw INNER, block_raw B, add_raw, explode_full, layout_dump
        # count steps
        n = len(case["steps"])
        # fill leading block_raw/add_raw steps with None
        for step in case["steps"]:
            if step["op"] in ("block_raw", "add_raw"):
                out.append({"ok": None})
            elif step["op"] == "explode_full":
                exploded = [dump(e) for e in ins.explode()]
                out.append({"ok": {"entities": exploded, "skipped": []}})
            elif step["op"] == "layout_dump":
                if step["name"] == "*Model_Space":
                    out.append({"ok": [dump(e) for e in doc.modelspace()]})
                else:
                    out.append({"ok": []})
            else:
                out.append({"ok": None})
        return {"ok": out}
    # fallback
    for step in case["steps"]:
        out.append({"ok": None})
    return {"ok": out}


def expected(case):
    if "custom" in case:
        return _expected_custom(case)
    spec = ALL_SPECS[case["id"] - 1]
    out = []
    for step in case["steps"]:
        op = step["op"]
        if op in ("block_raw", "add_raw"):
            out.append({"ok": None})
        elif op in ("virtual_full", "explode_full"):
            try:
                if "plain" in spec:
                    out.append({"ok": _run_expected_plain(spec)})
                else:
                    out.append({"ok": _run_expected(spec)})
            except Exception as ex:
                out.append({"error": type(ex).__name__})
        else:
            out.append({"ok": None})
    return {"ok": out}


PKG = "dxf-facade"
BIN = "explode_runner"


def test_block_parts_upstream_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
