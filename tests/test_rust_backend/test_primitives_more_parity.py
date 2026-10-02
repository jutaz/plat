# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: `disassemble.make_primitive` (test_416a leftovers) against Rust.

Covered: TEXT/ATTRIB/ATTDEF, MTEXT (incl. static columns), MESH, HATCH
(polyline boundary paths), IMAGE, wide LWPOLYLINE/POLYLINE, polyface/polymesh.

Not ported: TrueType/SHX font metrics (system dependent). The text cases use a
style with the `*monospace` font, which is fully portable.
"""

from __future__ import annotations

import ezdxf
import pytest
from ezdxf import disassemble
from ezdxf.entities import factory
from ezdxf.entities.mtext import MTextColumns
from ezdxf.entities.polyline import DXFVertex
from ezdxf.math import Vec3

from ._bridge import assert_parity


def v3(p):
    p = Vec3(p)
    return [p.x, p.y, p.z]


def benc(b):
    return [v3(b.extmin), v3(b.extmax)] if b.has_data else None


def make_doc():
    doc = ezdxf.new()
    doc.styles.get("Standard").dxf.font = "*monospace"
    return doc


def build(spec, doc):
    t = spec["type"]
    e = factory.new(t, dxfattribs=dict(spec.get("attribs", {})), doc=doc)
    if t == "LWPOLYLINE":
        e.set_points(spec["points"])
    elif t == "POLYLINE":
        for v in spec["vertices"]:
            e.vertices.append(DXFVertex.new(dxfattribs=v["attribs"]))
    elif t == "MTEXT":
        e.text = spec.get("text", "")
        c = spec.get("columns")
        if c:
            e._columns = MTextColumns.new_static_columns(
                c["count"], c["width"], c["gutter"], c["height"]
            )
    elif t == "MESH":
        e.vertices = spec["vertices"]
        e.faces = spec["faces"]
    elif t == "HATCH":
        for p in spec["paths"]:
            e.paths.add_polyline_path(
                p["vertices"], is_closed=p.get("closed", True)
            )
    elif t == "IMAGE":
        if "boundary_path" in spec:
            e.set_boundary_path(spec["boundary_path"])
    return e


def expected(case):
    doc = make_doc()
    try:
        spec = case["entity"]
        e = build(spec, doc)
        p = disassemble.make_primitive(e)
        verts = [v3(v) for v in p.vertices()]
        out = {
            "empty": bool(p.is_empty),
            "vertices": verts,
            "bbox": benc(p.bbox()),
            "bbox_fast": benc(p.bbox(fast=True)),
        }
        if spec["type"] == "MESH":
            out["nfaces"] = len(p.mesh.faces)
        return {"ok": out}
    except Exception as ex:
        return {"error": type(ex).__name__}


def ent(t, attribs=None, **kw):
    return {"type": t, "attribs": attribs or {}, **kw}


CASES: list[dict] = []


def add(name, spec):
    CASES.append({"id": f"{name}:{len(CASES)}", "fn": "prim_more", "entity": spec})


TEXT_BASE = {"text": "Hello World", "height": 2.5, "insert": [3, 4, 0]}
for ty in ("TEXT", "ATTRIB", "ATTDEF"):
    key = "tag" if ty == "ATTDEF" else "text"
    attribs = {**TEXT_BASE, key: "0123456789"}
    if ty == "ATTDEF":
        attribs["tag"] = "0123456789"
    add(f"{ty}_plain", ent(ty, attribs))
    add(f"{ty}_empty", ent(ty, {**attribs, key: ""}))

for halign in range(6):
    for valign in range(4):
        add(
            f"text_align_{halign}_{valign}",
            ent("TEXT", {**TEXT_BASE, "halign": halign, "valign": valign,
                         "align_point": [13, 9, 0], "rotation": 20}),
        )
for extra in (
    {"rotation": 30}, {"width": 0.5}, {"oblique": 15}, {"height": 5},
    {"text_generation_flag": 2}, {"text_generation_flag": 4},
    {"text_generation_flag": 6, "rotation": 10},
    {"extrusion": [0, 0, -1]}, {"extrusion": [1, 1, 1], "rotation": 20},
):
    add("text_extra", ent("TEXT", {**TEXT_BASE, **extra}))
add("text_tag_mtext_codes", ent("TEXT", {**TEXT_BASE, "text": "%%uabc%%d"}))

MT = {"char_height": 2.5, "insert": [1, 2, 0]}
MTEXTS = {
    "single": {"text": "Hello"},
    "multi": {"text": "Hello\\PWorld wide"},
    "empty": {"text": ""},
    "width": {"text": "aaa bbb ccc ddd eee fff", "attribs": {"width": 10}},
    "rect": {"text": "Hello", "attribs": {"rect_width": 7, "rect_height": 4}},
    "spacing": {"text": "a\\Pb\\Pc", "attribs": {"line_spacing_factor": 2}},
    "rotation": {"text": "Hello", "attribs": {"rotation": 30}},
    "direction": {"text": "Hello", "attribs": {"text_direction": [0, 1, 0]}},
    "extrusion": {"text": "Hello", "attribs": {"extrusion": [0, 0, -1]}},
    "extrusion_diag": {"text": "Hello", "attribs": {"extrusion": [1, 1, 1]}},
    "formatted": {"text": "{\\C1;red} \\Lunder\\l text"},
    "columns": {"text": "abc\\Ndef", "columns": {"count": 2, "width": 5, "gutter": 1, "height": 8}},
    "columns_no_height": {"text": "abc\\Ndefghi", "columns": {"count": 2, "width": 5, "gutter": 1, "height": 0}},
    "columns_no_width": {"text": "abc\\Ndefghi", "columns": {"count": 2, "width": 0, "gutter": 1, "height": 3}},
    "columns_none": {"text": "abc\\Ndefghi", "columns": {"count": 1, "width": 0, "gutter": 0, "height": 0}},
}
for name, m in MTEXTS.items():
    for ap in range(1, 10):
        if ap > 3 and name not in ("single", "multi", "columns"):
            continue
        attribs = {**MT, **m.get("attribs", {}), "attachment_point": ap}
        spec = ent("MTEXT", attribs, text=m["text"])
        if "columns" in m:
            spec["columns"] = m["columns"]
        add(f"mtext_{name}_{ap}", spec)

CUBE_V = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]
CUBE_F = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [3, 7, 6, 2], [0, 4, 7, 3]]
add("mesh_cube", {"type": "MESH", "attribs": {}, "vertices": CUBE_V, "faces": CUBE_F})
add("mesh_closed_faces", {"type": "MESH", "attribs": {}, "vertices": CUBE_V,
                          "faces": [[0, 3, 2, 1, 0], [0, 1], [4, 5, 6, 7]]})
add("mesh_empty", {"type": "MESH", "attribs": {}, "vertices": [], "faces": []})
add("mesh_no_faces", {"type": "MESH", "attribs": {}, "vertices": CUBE_V, "faces": []})

SQ = [[0, 0], [4, 0], [4, 3], [0, 3]]
add("hatch_square", {"type": "HATCH", "attribs": {}, "paths": [{"vertices": SQ}]})
add("hatch_open", {"type": "HATCH", "attribs": {}, "paths": [{"vertices": SQ, "closed": False}]})
add("hatch_two", {"type": "HATCH", "attribs": {}, "paths": [
    {"vertices": SQ}, {"vertices": [[10, 10], [12, 10], [12, 12]]}]})
add("hatch_bulge", {"type": "HATCH", "attribs": {}, "paths": [
    {"vertices": [[0, 0, 0.5], [4, 0, 0], [4, 3, -0.3]]}]})
add("hatch_elev_ext", {"type": "HATCH", "attribs": {"elevation": [0, 0, 2], "extrusion": [0, 0, -1]},
                       "paths": [{"vertices": SQ}]})
add("hatch_none", {"type": "HATCH", "attribs": {}, "paths": []})

IMG = {"insert": [0, 0, 0], "u_pixel": [1, 0, 0], "v_pixel": [0, 1, 0], "image_size": [200, 100]}
add("image_default", ent("IMAGE", IMG))
add("image_boundary_rect", ent("IMAGE", IMG, boundary_path=[[-0.5, -0.5], [199.5, 99.5]]))
add("image_boundary_poly", ent("IMAGE", IMG, boundary_path=[[0, 0], [100, 0], [100, 50], [50, 80]]))
add("image_transformed", ent("IMAGE", {**IMG, "insert": [5, 5, 1], "u_pixel": [0.5, 0.5, 0],
                                        "v_pixel": [-0.5, 0.5, 0]}))
add("image_missing_attribs", ent("IMAGE", {}))

LW = [[0, 0], [5, 0], [5, 5]]
add("lw_wide", ent("LWPOLYLINE", {"const_width": 1}, points=[[p[0], p[1], 0, 0, 0] for p in LW]))
add("lw_start_end", ent("LWPOLYLINE", {}, points=[[0, 0, 0.5, 0.2, 0], [5, 0, 0.3, 0.1, 0], [5, 5, 0, 0, 0]]))
add("lw_closed_wide", ent("LWPOLYLINE", {"flags": 1, "const_width": 0.5}, points=[[0, 0, 0, 0, 0], [4, 0, 0, 0, 0], [4, 4, 0, 0, 0]]))
add("lw_wide_bulge", ent("LWPOLYLINE", {"const_width": 0.4}, points=[[0, 0, 0, 0, 0.5], [4, 0, 0, 0, 0], [4, 4, 0, 0, 0]]))
add("lw_narrow", ent("LWPOLYLINE", {}, points=[[0, 0, 0, 0, 0], [4, 0, 0, 0, 0]]))


def pv(loc, **kw):
    return {"attribs": {"location": loc, **kw}}


add("pl2d_wide", ent("POLYLINE", {"flags": 0}, vertices=[
    pv([0, 0, 0], start_width=0.5, end_width=0.5), pv([5, 0, 0], start_width=0.5, end_width=0.5),
    pv([5, 5, 0])]))
add("pl2d_taper", ent("POLYLINE", {"flags": 0}, vertices=[
    pv([0, 0, 0], start_width=1, end_width=0), pv([5, 0, 0], start_width=0.2, end_width=0.4),
    pv([5, 5, 0])]))
add("pl2d_closed_wide", ent("POLYLINE", {"flags": 1}, vertices=[
    pv([0, 0, 0], start_width=0.5, end_width=0.5), pv([4, 0, 0], start_width=0.5, end_width=0.5),
    pv([4, 4, 0], start_width=0.5, end_width=0.5)]))
add("pl2d_default_width", ent("POLYLINE", {"flags": 0, "default_start_width": 0.3, "default_end_width": 0.3},
                              vertices=[pv([0, 0, 0]), pv([5, 0, 0]), pv([5, 5, 0])]))
add("pl2d_narrow", ent("POLYLINE", {"flags": 0}, vertices=[pv([0, 0, 0]), pv([5, 0, 0])]))

def polyface_spec(faces):
    pts, recs = [], []
    for f in faces:
        idx = []
        for p in f:
            if p not in pts:
                pts.append(p)
            idx.append(pts.index(p) + 1)
        idx += [0] * (4 - len(idx))
        recs.append({"attribs": {"flags": 128, "vtx0": idx[0], "vtx1": idx[1], "vtx2": idx[2], "vtx3": idx[3]}})
    verts = [{"attribs": {"location": list(p), "flags": 192}} for p in pts]
    return ent("POLYLINE", {"flags": 64}, vertices=verts + recs)


add("polyface", polyface_spec([
    [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)],
    [(1, 0, 0), (2, 0, 0), (2, 1, 0), (1, 1, 0)]]))
add("polyface_tri", polyface_spec([
    [(0, 0, 0), (1, 0, 0), (0, 1, 0)], [(0, 0, 0), (0, 1, 0), (0, 0, 1)]]))
add("polymesh", ent("POLYLINE", {"flags": 16, "m_count": 3, "n_count": 3}, vertices=[
    {"attribs": {"location": [x, y, (x + y) % 2], "flags": 64}} for x in range(3) for y in range(3)]))
add("polymesh_short", ent("POLYLINE", {"flags": 16, "m_count": 3, "n_count": 3}, vertices=[
    {"attribs": {"location": [x, 0, 0], "flags": 64}} for x in range(4)]))


@pytest.mark.parametrize("chunk", range(4))
def test_primitives_more(tmp_path, chunk):
    cases = CASES[chunk::4]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="text_bbox_runner")


# --- test_416b TestSourceBlockReferences: link structure of virtual INSERTs ---

def pt(x, y):
    return ent("POINT", {"location": [x, y, 0]})


def ins_spec(name, x, y, **kw):
    return ent("INSERT", {"name": name, "insert": [x, y, 0], **kw})


CHAIN_BLOCKS = {
    "BLK0": {"base_point": [0, 0, 0], "entities": [pt(0, 1), pt(0, 2), ins_spec("BLK1", 1, 1)]},
    "BLK1": {"base_point": [0, 0, 0], "entities": [pt(1, 1), pt(1, 2), ins_spec("BLK2", 2, 2)]},
    "BLK2": {"base_point": [0, 0, 0], "entities": [pt(2, 1), pt(2, 2)]},
    "EMPTY": {"base_point": [0, 0, 0], "entities": []},
    "TWICE": {"base_point": [0, 0, 0], "entities": [ins_spec("BLK2", 0, 0), pt(9, 9), ins_spec("BLK2", 5, 5)]},
    "LOOP": {"base_point": [0, 0, 0], "entities": [ins_spec("BLK2", 0, 0, rotation=30)]},
}
CHAIN_WORLDS = {
    "nested": [ins_spec("BLK0", 0, 0)],
    "two_top": [ins_spec("BLK0", 0, 0), ins_spec("BLK1", 5, 5)],
    "plain_then_ref": [pt(7, 7), ins_spec("BLK2", 0, 0), pt(8, 8)],
    "empty_block": [ins_spec("EMPTY", 0, 0), pt(1, 1)],
    "sibling_refs": [ins_spec("TWICE", 0, 0), ins_spec("TWICE", 1, 1)],
    "rotated": [ins_spec("LOOP", 0, 0, rotation=45, xscale=2, yscale=2, zscale=2)],
    "missing": [ins_spec("NOPE", 0, 0)],
    "none": [],
}
CHAIN_CASES = [
    {"id": f"chain:{k}", "fn": "source_chain", "entities": v, "blocks": CHAIN_BLOCKS}
    for k, v in CHAIN_WORLDS.items()
]


def expected_chain(case):
    try:
        doc = ezdxf.new()
        for name, b in case["blocks"].items():
            blk = doc.blocks.new(name, base_point=b["base_point"])
            for s in b["entities"]:
                blk.add_entity(build(s, doc))
        ents = [build(s, doc) for s in case["entities"]]
        refs, order, leaves = [], [], []

        def number(r):
            for i, o in enumerate(order):
                if o is r:
                    return i
            order.append(r)
            return len(order) - 1

        for e in disassemble.recursive_decompose(ents):
            first = e.source_block_reference
            leaves.append(number(first) if first is not None else None)
            cur = first
            while cur is not None:
                number(cur)
                cur = cur.source_block_reference
        table = []
        for o in order:
            parent = o.source_block_reference
            table.append({
                "name": o.dxf.name,
                "parent": None if parent is None else number(parent),
            })
        return {"ok": {"leaves": leaves, "refs": table}}
    except Exception as ex:
        return {"error": type(ex).__name__}


def test_source_block_reference_chain(tmp_path):
    assert_parity(CHAIN_CASES, expected_chain, tmp_path, pkg="dxf-entity", bin="text_bbox_runner")
