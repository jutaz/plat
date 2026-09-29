# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MLEADERSTYLE / MLINESTYLE behavior evaluated against Rust.

Scoped: MLEADERSTYLE (46 flat scalars in definition order, R2000
gate); MLINESTYLE (6 scalars + 71-counted 49/62/6 element triples as
side storage, R2000 gate). Python `MLeaderStyle`/`MLineStyle` are the
oracles. Document paths (update_all, resources, audit) out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.mleader import (
    MLeaderStyle,
    acdb_mleader_style,
    acdb_mleader_style_group_codes,
)
from ezdxf.entities.mline import (
    MLineStyle,
    acdb_mline_style,
    acdb_mline_style_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

MLEADERSTYLE_ATTRS = [
    "unknown1", "content_type", "draw_mleader_order_type",
    "draw_leader_order_type", "max_leader_segments_points",
    "first_segment_angle_constraint", "second_segment_angle_constraint",
    "leader_type", "leader_line_color", "leader_linetype_handle",
    "leader_lineweight", "has_landing", "landing_gap_size", "has_dogleg",
    "dogleg_length", "name", "arrow_head_handle", "arrow_head_size",
    "default_text_content", "text_style_handle",
    "text_left_attachment_type", "text_angle_type", "text_alignment_type",
    "text_right_attachment_type", "text_color", "char_height",
    "has_text_frame", "text_align_always_left", "align_space",
    "has_block_scaling", "block_record_handle", "block_color",
    "block_scale_x", "block_scale_y", "block_scale_z",
    "has_block_rotation", "block_rotation", "block_connection_type",
    "scale", "overwrite_property_value", "is_annotative",
    "break_gap_size", "text_attachment_direction",
    "text_bottom_attachment_type", "text_top_attachment_type",
    "unknown2",
]

MLINESTYLE_ATTRS = [
    "name", "flags", "description", "fill_color", "start_angle",
    "end_angle",
]

MLEADERSTYLE_TEXT = """0
MLEADERSTYLE
5
ABBA
330
0
100
AcDbMLeaderStyle
179
2
170
2
171
1
172
0
90
2
40
0.0
41
0.0
173
1
91
0
340
AA
92
-2
290
1
42
2.0
291
1
43
8.0
3
Test
341
BB
44
4.0
300

342
CC
174
1
175
1
176
0
178
1
93
7
45
4.0
292
0
297
0
46
4.0
293
0
343
DD
94
7
47
1.0
49
1.0
140
1.0
294
1
141
0.0
177
0
142
1.0
295
0
296
0
143
3.75
271
0
272
9
273
9
"""

MLINESTYLE_TEXT = """0
MLINESTYLE
5
ABBA
330
0
100
AcDbMlineStyle
2
Test
70
0
3
desc
62
256
51
90.0
52
90.0
71
2
49
0.5
62
1
6
BYLAYER
49
-0.5
62
3
6
DASHED
"""


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def obj_schema(defs, names) -> dict:
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        schema[name] = {
            "code": dxfattrib.code,
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def mleaderstyle_session(text, dxfattribs, steps) -> list:
    entity = (
        MLeaderStyle.from_text(text)
        if text is not None
        else MLeaderStyle.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in MLEADERSTYLE_ATTRS:
                    view[name] = entity.dxf.get(name, None)
                results.append({"ok": view})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


def mlinestyle_session(text, dxfattribs, steps) -> list:
    entity = (
        MLineStyle.from_text(text)
        if text is not None
        else MLineStyle.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in MLINESTYLE_ATTRS:
                    view[name] = entity.dxf.get(name, None)
                view["elements"] = [
                    [e.offset, e.color, e.linetype] for e in entity.elements
                ]
                results.append({"ok": view})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


STYLE_CASES = [
    {
        "id": "load-mleaderstyle",
        "ty": "mleaderstyle",
        "dxftype": "MLEADERSTYLE",
        "text": MLEADERSTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "mleaderstyle-below-gate",
        "ty": "mleaderstyle",
        "dxftype": "MLEADERSTYLE",
        "text": MLEADERSTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-mlinestyle",
        "ty": "mlinestyle",
        "dxftype": "MLINESTYLE",
        "text": MLINESTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "mlinestyle-below-gate",
        "ty": "mlinestyle",
        "dxftype": "MLINESTYLE",
        "text": MLINESTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]

MLEADERSTYLE_DEFS = DXFAttributes(base_class, acdb_mleader_style)
MLINESTYLE_DEFS = DXFAttributes(base_class, acdb_mline_style)


def obj_payload(case: dict) -> dict:
    if case["ty"] == "mleaderstyle":
        attrs = MLEADERSTYLE_ATTRS
        schema = obj_schema(MLEADERSTYLE_DEFS, ["handle", "owner"] + attrs)
        mapping = {
            str(k): v
            for k, v in _merge_codes(acdb_mleader_style_group_codes).items()
        }
        marker = "AcDbMLeaderStyle"
    else:
        attrs = MLINESTYLE_ATTRS
        schema = obj_schema(MLINESTYLE_DEFS, ["handle", "owner"] + attrs)
        mapping = {
            str(k): v
            for k, v in _merge_codes(acdb_mline_style_group_codes).items()
        }
        marker = "AcDbMlineStyle"
    return {
        "id": case["id"],
        "ty": case["ty"],
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": mapping,
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": marker, "attrs": attrs},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "mleaderstyle":
        return mleaderstyle_session(case["text"], case["dxfattribs"], case["steps"])
    return mlinestyle_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_mleader_mline_style_match_oracle(tmp_path):
    for case in STYLE_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
