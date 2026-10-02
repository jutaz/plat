# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: test_213 MINSERT property level (`Insert.grid`, `mcount`,
`multi_insert` incl. rotation, attrib offsets and discarded grid attribs)."""

from __future__ import annotations

from ezdxf.entities import Attrib, Insert

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import err

GRIDS = {
    "default": {},
    "2x3": {"size": [2, 3], "spacing": [0.5, 2]},
    "zero_spacing": {"size": [2, 2], "spacing": [0, 0]},
    "row_only": {"size": [3, 2], "spacing": [1, 0]},
    "rot90": {"size": [2, 2], "spacing": [1, 2], "rotation": 90},
    "rot30": {"size": [2, 3], "spacing": [1.5, 2], "rotation": 30.0},
    "bad_size": {"size": [2, 2, 1], "spacing": [1, 1]},
    "bad_spacing": {"size": [2, 2], "spacing": [1, 1, 1]},
    "int_size": {"size": 2},
    "no_insert": {"size": [2, 2], "spacing": [1, 1], "insert": None},
}


def build(case):
    ins = Insert.new(dxfattribs={"insert": case["insert"]}) if case["insert"] is not None else Insert.new()
    if "rotation" in case:
        ins.dxf.rotation = case["rotation"]
    for p in case["attribs"]:
        ins.attribs.append(Attrib.new(dxfattribs={"insert": p, "tag": "T"}))
    return ins


def expected(case):
    try:
        ins = build(case)
        if "size" in case:
            if "spacing" in case:
                ins.grid(size=tuple(case["size"]) if isinstance(case["size"], list) else case["size"],
                         spacing=tuple(case["spacing"]))
            else:
                ins.grid(size=tuple(case["size"]) if isinstance(case["size"], list) else case["size"])
        items = []
        for v in ins.multi_insert() if ins.mcount > 1 else []:
            items.append({
                "insert": list(map(float, v.dxf.insert)),
                "attribs": [list(map(float, a.dxf.insert)) for a in v.attribs],
                "has_grid_attribs": v.dxf.hasattr("row_count") or v.dxf.hasattr("column_spacing"),
            })
        return {"ok": {"mcount": ins.mcount, "items": items}}
    except Exception as e:
        return err(e)


def cases():
    out = []
    for name, g in GRIDS.items():
        c = {"id": name, "ty": "insert_grid", "insert": [1, 2, 0], "attribs": [[0, 0, 0], [0.5, 0.25, 0]], **g}
        out.append(c)
    return out


def test_entity_more2_parity(tmp_path):
    assert_parity(cases(), expected, tmp_path, pkg="dxf-entity", bin="entity_more2_runner")
