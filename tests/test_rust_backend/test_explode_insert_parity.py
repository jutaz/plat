# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: INSERT explode (`ezdxf.explode`) at entity level.

Python is the live oracle; the Rust side is `explode_runner` (cases
"virtual_block_ref" and "explode_block_ref"). Block content is an explicit
entity list. Covers the Drawing-free parts of test_526_explode and
test_414_block_reference_content.
"""
from __future__ import annotations

import itertools
import json

import pytest

import ezdxf
from ezdxf import explode
from ezdxf.entities import Insert

from ._bridge import assert_parity
from .test_entity_ops_upright_parity import err
from .test_explode_transform_parity import build_entity, dump_entity, hatch


def build_world(case):
    doc = ezdxf.new()
    for name, b in case["blocks"].items():
        blk = doc.blocks.new(name, base_point=tuple(b["base_point"]))
        for d in b["entities"]:
            blk.add_entity(build_entity(d))
    ins = build_entity(case["insert"])
    ins.doc = doc
    return doc, ins


def dumps(entities):
    return [dump_entity(e) for e in entities]


def f_virtual(case):
    try:
        _, ins = build_world(case)
        skipped = []
        ents = list(
            explode.virtual_block_reference_entities(
                ins, skipped_entity_callback=lambda e, r: skipped.append([e.dxftype(), r])
            )
        )
        return {"ok": {"entities": dumps(ents), "skipped": skipped}}
    except Exception as ex:
        return err(ex)


def f_explode(case):
    try:
        _, ins = build_world(case)
        singles = ins.multi_insert() if ins.mcount > 1 else [ins]
        out = []
        for s in singles:
            out.extend(explode.virtual_block_reference_entities(s))
            for at in s.attribs:
                out.append(explode.attrib_to_text(at))
        return {"ok": {"entities": dumps(out)}}
    except Exception as ex:
        return err(ex)


def expected(case):
    f = f_virtual if case["ty"] == "virtual_block_ref" else f_explode
    return json.loads(json.dumps(f(case)))


def norm(d):
    return dump_entity(build_entity(d))


def ent(ty, attribs, **kw):
    return dict({"type": ty, "attribs": attribs}, **kw)


def insert(name, attribs=None, attribs_list=()):
    a = {"name": name}
    a.update(attribs or {})
    return ent("INSERT", a, attrib_entities=list(attribs_list))


def block(entities, base_point=(0, 0, 0)):
    return {"base_point": list(base_point), "entities": entities}


LINE = ent("LINE", {"start": [0, 0, 0], "end": [1, 0, 0]})
LINE2 = ent("LINE", {"start": [1, 2, 3], "end": [-4, 5, 0.5]})
CIRCLE = ent("CIRCLE", {"center": [1, 1, 0], "radius": 2})
ARC = ent("ARC", {"center": [1, 1, 0], "radius": 2, "start_angle": 20, "end_angle": 100})
ELLIPSE = ent(
    "ELLIPSE",
    {
        "center": [1, 1, 0],
        "major_axis": [2, 1, 0],
        "ratio": 0.5,
        "start_param": 0.3,
        "end_param": 4.0,
    },
)
POINT = ent("POINT", {"location": [3, 4, 0]})
LW_BULGE = ent(
    "LWPOLYLINE",
    {"flags": 0},
    points=[[0, 0, 0, 0, 0.5], [4, 0, 0, 0, 0], [4, 3, 0, 0, -0.25]],
)
TEXT = ent("TEXT", {"insert": [1, 1, 0], "text": "abc", "height": 1})
ATTDEF = ent("ATTDEF", {"insert": [0, 0, 0], "tag": "T", "text": "x"})
VIEWPORT = ent("VIEWPORT", {"center": [0, 0, 0]})
CIRCLE0 = ent("CIRCLE", {"center": [1, 1, 0], "radius": 0})
ARC0 = ent("ARC", {"center": [0, 0, 0], "radius": 0, "start_angle": 0, "end_angle": 90})
H_EDGE = [
    {
        "type": "edge",
        "edges": [
            {"type": "line", "start": [0, 0], "end": [4, 0]},
            {"type": "arc", "center": [2, 0], "radius": 2, "start_angle": 0, "end_angle": 180, "ccw": True},
        ],
        "flags": 1,
    }
]

SCALES = [(1, 1, 1), (2, 2, 2), (2, 1, 1), (1, -1, 1), (-1, 1, 1), (2, 0.5, 1), (-2, -2, 1), (1, 1, -1)]
ROTATIONS = [0, 30, 90]
EXTRUSIONS = [[0, 0, 1], [0, 0, -1], [1, 1, 1]]


def virtual_cases():
    out = []

    def add(name, ins, blocks):
        out.append(
            {
                "ty": "virtual_block_ref",
                "name": name,
                "insert": norm(ins),
                "blocks": {k: dict(v, entities=[norm(e) for e in v["entities"]]) for k, v in blocks.items()},
            }
        )

    # test_526 simple
    add("simple", insert("B", {"insert": [3, 4, 5]}), {"B": block([LINE])})
    # test_526 nested with InsertTransformationError recursion
    nested = {
        "BLK1": block([LINE2, insert("BLK2", {"insert": [1, 2, 3], "xscale": 2, "rotation": 15})]),
        "BLK2": block([LINE, CIRCLE, ARC]),
    }
    add(
        "nested_ok",
        insert("BLK1", {"insert": [1, 1, 1], "xscale": 7, "yscale": 3, "zscale": 1, "rotation": 30, "extrusion": [1, 1, 1]}),
        nested,
    )
    add(
        "nested_nonuniform_inner",
        insert("BLK1", {"insert": [1, 1, 1], "xscale": 7, "yscale": 3, "zscale": 1, "rotation": 30, "extrusion": [1, 1, 1]}),
        {
            "BLK1": block([LINE2, insert("BLK2", {"insert": [1, 2, 3], "xscale": 1, "yscale": 2, "zscale": 3})]),
            "BLK2": block([LINE, CIRCLE, ARC, ELLIPSE]),
        },
    )
    add(
        "nested_deep",
        insert("A", {"insert": [1, 0, 0], "rotation": 45}),
        {
            "A": block([insert("B", {"insert": [1, 1, 0], "xscale": 2, "yscale": 2, "rotation": 10})]),
            "B": block([insert("C", {"insert": [0, 1, 0], "extrusion": [0, 0, -1]})]),
            "C": block([LINE2, ARC]),
        },
    )
    add(
        "hatch_scale",
        insert("B", {"insert": [0, 0, 0], "xscale": 10, "yscale": 20, "zscale": 1}),
        {"B": block([hatch({"pattern_scale": 1, "associative": 1}, H_EDGE, [[0, [0, 0], [0, 1], []]])])},
    )
    add(
        "hatch_critical_edges",
        insert("B", {"insert": [1, 2, 0], "xscale": 2, "yscale": 0.5, "rotation": 20}),
        {"B": block([hatch({"pattern_scale": 1}, H_EDGE)])},
    )
    # test_414
    add(
        "polyline_bulge_yscale",
        insert("B", {"insert": [0, 0, 0], "yscale": 0.5}),
        {"B": block([LW_BULGE])},
    )
    add(
        "ellipse_uniform2",
        insert("B", {"insert": [1, 1, 0], "xscale": 2, "yscale": 2, "zscale": 2}),
        {"B": block([ELLIPSE])},
    )
    for (sx, sy, sz), rot, ext in itertools.product(SCALES, ROTATIONS, EXTRUSIONS):
        add(
            f"grid_{sx}_{sy}_{sz}_{rot}_{ext}",
            insert("B", {"insert": [2, 3, 1], "xscale": sx, "yscale": sy, "zscale": sz, "rotation": rot, "extrusion": ext}),
            {"B": block([ARC, CIRCLE, ELLIPSE, POINT, LINE2, TEXT], base_point=(1, 1, 0))},
        )
    add("attdef_skipped", insert("B"), {"B": block([ATTDEF, LINE])})
    add("viewport_skipped", insert("B"), {"B": block([VIEWPORT, LINE])})
    add("radius_zero", insert("B", {"xscale": 2, "yscale": 1}), {"B": block([CIRCLE0, ARC0, LINE])})
    add("radius_zero_uniform", insert("B"), {"B": block([CIRCLE0, ARC0])})
    add("missing_block", insert("NOPE"), {"B": block([LINE])})
    add("empty_block", insert("B", {"insert": [1, 2, 3]}), {"B": block([])})
    add("base_point", insert("B", {"insert": [5, 5, 5], "rotation": 90}), {"B": block([LINE, ARC], base_point=(1, 2, 3))})
    add("zero_scale", insert("B", {"xscale": 0}), {"B": block([LINE])})
    add("neg_uniform", insert("B", {"xscale": -1, "yscale": -1, "zscale": -1}), {"B": block([ARC, ELLIPSE, LW_BULGE])})
    return out


def explode_cases():
    out = []

    def add(name, ins, blocks):
        out.append(
            {
                "ty": "explode_block_ref",
                "name": name,
                "insert": norm(ins),
                "blocks": {k: dict(v, entities=[norm(e) for e in v["entities"]]) for k, v in blocks.items()},
            }
        )

    attrib = {"insert": [1, 1, 0], "tag": "TAG", "text": "val", "height": 0.5}
    attrib2 = {"insert": [2, 1, 0], "tag": "TAG2", "text": "v2", "height": 0.5, "rotation": 30}
    add("attribs", insert("B", {"insert": [3, 3, 0]}, [attrib, attrib2]), {"B": block([LINE, ATTDEF])})
    add(
        "minsert",
        insert("B", {"insert": [1, 1, 0], "row_count": 2, "column_count": 3, "row_spacing": 2, "column_spacing": 3}),
        {"B": block([LINE, CIRCLE])},
    )
    add(
        "minsert_rot",
        insert(
            "B",
            {"insert": [1, 1, 0], "row_count": 3, "column_count": 2, "row_spacing": 2, "column_spacing": 3, "rotation": 30},
            [attrib],
        ),
        {"B": block([LINE])},
    )
    add(
        "minsert_one_col",
        insert("B", {"row_count": 3, "column_count": 4, "row_spacing": 2, "column_spacing": 0}),
        {"B": block([POINT])},
    )
    add("minsert_no_spacing", insert("B", {"row_count": 3, "column_count": 4}), {"B": block([POINT])})
    add("no_attribs", insert("B", {"insert": [1, 2, 3]}), {"B": block([LINE2])})
    add("missing_block", insert("NOPE"), {"B": block([LINE])})
    return out


def all_cases():
    return virtual_cases() + explode_cases()


@pytest.mark.parametrize("chunk", range(4))
def test_explode_insert_parity(chunk, tmp_path):
    cases = [dict(c, id=f"i{i}") for i, c in enumerate(all_cases()) if i % 4 == chunk]
    assert_parity(cases, expected, tmp_path, pkg="dxf-entity", bin="explode_runner")
