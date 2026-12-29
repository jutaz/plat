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
    if hasattr(v, "name"):
        return v.name
    return v


def dump(e) -> dict:
    attribs = {k: _json(v) for k, v in e.dxf.all_existing_dxf_attribs().items() if k not in HIDDEN}
    out = {"type": e.dxftype(), "attribs": attribs}
    if e.dxftype() == "MTEXT":
        out["text"] = e.text
    if e.dxftype() == "LWPOLYLINE":
        out["points"] = [[p[0], p[1], p[2], p[3], p[4]] for p in e.get_points("xyseb")]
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


def _add_unrendered_dim(blk):
    d = blk.add_linear_dim(base=(0, 2, 0), p1=(0, 0, 0), p2=(5, 0, 0))
    return d.dimension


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
            SPECS.append({"kind": kind, "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": True, "nested": False, "extrusion": None})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "rotation": 30, "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": False, "extrusion": None})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1, "extrusion": [0, 0, -1]}, "op": op, "render": True, "nested": False, "extrusion": (0, 0, -1)})
for op in ["virtual_full", "explode_full"]:
    SPECS.append({"kind": "linear", "insert": {"insert": [0, 0, 0], "xscale": 2, "yscale": 1, "zscale": 1}, "op": op, "render": True, "nested": True, "extrusion": None})
for sname, scale in scales:
    for op in ["virtual_full", "explode_full"]:
        SPECS.append({"kind": "linear", "insert": {"insert": [10, 20, 0], **scale}, "op": op, "render": False, "nested": False, "extrusion": None})


def materialize_case(i, spec):
    doc = make_doc()
    dim_holder = "INNER" if spec["nested"] else "B"
    blk = doc.blocks.new(dim_holder)
    if spec["render"]:
        dim = _add_rendered_dim(blk, spec["kind"], extrusion=spec["extrusion"])
        geom_name = dim.dxf.geometry
        geom_ents = [dump(e) for e in doc.blocks.get(geom_name)]
    else:
        dim = _add_unrendered_dim(blk)
        geom_name = None
        geom_ents = []
    dim_dump = dump(dim)

    steps = []
    if geom_name:
        steps.append({"op": "block_raw", "name": geom_name, "entities": geom_ents})
    steps.append({"op": "block_raw", "name": dim_holder, "entities": [dim_dump]})
    if spec["nested"]:
        steps.append({"op": "block_raw", "name": "B", "entities": [{"type": "INSERT", "attribs": {"name": "INNER", "insert": [2, 0, 0]}}]})
    steps.append({"op": "add_raw", "as": "r", "kind": "INSERT", "attribs": {"name": "B", **spec["insert"]}})
    steps.append({"op": spec["op"], "ref": "r"})
    return {"id": i, "version": "R2010", "steps": steps}


CASES = [materialize_case(i + 1, s) for i, s in enumerate(SPECS)]


def _run_expected(spec):
    doc = make_doc()
    dim_holder = "INNER" if spec["nested"] else "B"
    blk = doc.blocks.new(dim_holder)
    if spec["render"]:
        _add_rendered_dim(blk, spec["kind"], extrusion=spec["extrusion"])
    else:
        _add_unrendered_dim(blk)
    if spec["nested"]:
        outer = doc.blocks.new("B")
        outer.add_blockref("INNER", (2, 0, 0))
    ins_attribs = dict(spec["insert"])
    ins = doc.modelspace().add_blockref("B", ins_attribs.pop("insert", (0, 0, 0)), dxfattribs=ins_attribs)
    if spec["op"] == "virtual_full":
        ents = list(ins.virtual_entities())
    else:
        ents = list(ins.explode())
    return {"entities": [dump(e) for e in ents], "skipped": []}


def expected(case):
    spec = SPECS[case["id"] - 1]
    out = []
    for step in case["steps"]:
        op = step["op"]
        if op in ("block_raw", "add_raw"):
            out.append({"ok": None})
        elif op in ("virtual_full", "explode_full"):
            try:
                out.append({"ok": _run_expected(spec)})
            except Exception as ex:
                out.append({"error": type(ex).__name__})
        else:
            out.append({"ok": None})
    return {"ok": out}


PKG = "dxf-doc"
BIN = "explode_doc_runner"


def test_block_parts_upstream_parity(tmp_path):
    assert_parity(CASES, expected, tmp_path, PKG, BIN)
