# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MULTILEADER behavior evaluated against Rust.

Scoped to the MULTILEADER entity: R2000 load/export (AcDbMLeader scalar
block in explicit export order), R2007+ arrow_heads (94/345) and
block_attribs (330/177/44/302) repeat groups, R2007/R2010/R2013 version
tails, opaque CONTEXT_DATA (300..301) passthrough, fresh-entity defaults.
Context geometry is opaque side storage (verbatim re-emit); transform is
out of scope (needs structured context). Python `MultiLeader` is the
oracle. The MLEADER synonym is the same class under another DXFTYPE.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.mleader import (
    MLeader,
    MultiLeader,
    acdb_mleader,
    acdb_mleader_group_codes,
)
from ezdxf.lldxf.const import (
    DXF2000,
    DXF2007,
    DXF2010,
    DXF2013,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbMLeader"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_mleader_codes = _merge_codes(acdb_entity_group_codes, acdb_mleader_group_codes)

MULTILEADER_R2007 = """0
MULTILEADER
5
0
330
0
100
AcDbEntity
8
0
100
AcDbMLeader
270
2
300
CONTEXT_DATA{
40
1.0
10
0.0
20
0.0
30
0.0
41
4.0
140
4.0
145
2.0
174
1
175
1
176
0
177
0
290
0
296
0
110
0.0
120
0.0
130
0.0
111
1.0
121
0.0
131
0.0
112
0.0
122
1.0
132
0.0
297
0
272
9
273
9
301
}
340
AB
90
3
170
1
91
256
341
CD
171
-2
290
1
291
1
41
8.0
42
4.0
172
2
343
EF
173
1
95
1
174
1
175
2
92
256
292
0
93
256
10
1.0
20
1.0
30
1.0
43
0.0
176
0
293
0
94
0
345
11
94
1
345
12
330
AA
177
0
44
2.5
302
first attrib
330
BB
177
1
44
3.5
302
second attrib
294
0
178
0
179
1
45
1.0
"""

MULTILEADER_R2013 = MULTILEADER_R2007.replace(
    "45\n1.0\n",
    "45\n2.0\n271\n0\n272\n9\n273\n9\n295\n1\n",
)

MLEADER_R2007 = MULTILEADER_R2007.replace("MULTILEADER", "MLEADER", 1)


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


MULTILEADER_NAMES = [
    "handle", "owner", "paperspace", "layer", "color", "linetype",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "version", "style_handle",
    "property_override_flags", "leader_type", "leader_line_color",
    "leader_linetype_handle", "leader_lineweight", "has_landing",
    "has_dogleg", "dogleg_length", "arrow_head_handle", "arrow_head_size",
    "content_type", "text_style_handle", "text_left_attachment_type",
    "text_right_attachment_type", "text_angle_type", "text_alignment_type",
    "text_color", "has_text_frame", "block_record_handle", "block_color",
    "block_scale_vector", "block_rotation", "block_connection_type",
    "is_annotative", "is_text_direction_negative", "text_IPE_align",
    "text_attachment_point", "scale", "text_attachment_direction",
    "text_bottom_attachment_type", "text_top_attachment_type",
    "leader_extend_to_text",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBMLEADER_ATTRS = [
    "version", "style_handle", "property_override_flags", "leader_type",
    "leader_line_color", "leader_linetype_handle", "leader_lineweight",
    "has_landing", "has_dogleg", "dogleg_length", "arrow_head_handle",
    "arrow_head_size", "content_type", "text_style_handle",
    "text_left_attachment_type", "text_right_attachment_type",
    "text_angle_type", "text_alignment_type", "text_color",
    "has_text_frame", "block_record_handle", "block_color",
    "block_scale_vector", "block_rotation", "block_connection_type",
    "is_annotative", "is_text_direction_negative", "text_IPE_align",
    "text_attachment_point", "scale", "text_attachment_direction",
    "text_bottom_attachment_type", "text_top_attachment_type",
    "leader_extend_to_text",
]


def mleader_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_mleader)
    schema = {}
    for name in MULTILEADER_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def _context_tags(entity) -> list:
    collector = TagCollector(dxfversion=LATEST_DXF_VERSION, optional=True)
    entity.context.export_dxf(collector)
    return freeze_tags(collector.tags)


def mleader_session(cls, text, dxfattribs, steps) -> list:
    if text is not None:
        entity = cls.from_text(text)
    else:
        entity = cls.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "version": entity.dxf.version,
                            "leader_type": entity.dxf.leader_type,
                            "content_type": entity.dxf.content_type,
                            "dogleg_length": entity.dxf.dogleg_length,
                            "arrow_head_size": entity.dxf.arrow_head_size,
                            "scale": freeze(entity.dxf.get("scale", None)),
                            "text_attachment_direction": freeze(
                                entity.dxf.get("text_attachment_direction", None)
                            ),
                            "block_scale_vector": freeze(entity.dxf.block_scale_vector),
                            "block_rotation": entity.dxf.block_rotation,
                            "arrow_heads": [
                                [h.index, h.handle] for h in entity.arrow_heads
                            ],
                            "block_attribs": [
                                [a.handle, a.index, a.width, a.text]
                                for a in entity.block_attribs
                            ],
                            "context": _context_tags(entity),
                        }
                    }
                )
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


FULL_SCALARS = {
    "version": 2,
    "style_handle": "AB",
    "property_override_flags": 3,
    "leader_type": 1,
    "leader_line_color": 256,
    "leader_linetype_handle": "CD",
    "leader_lineweight": -2,
    "has_landing": 1,
    "has_dogleg": 1,
    "dogleg_length": 8.0,
    "arrow_head_size": 4.0,
    "content_type": 2,
    "text_style_handle": "EF",
    "text_left_attachment_type": 1,
    "text_right_attachment_type": 1,
    "text_angle_type": 1,
    "text_alignment_type": 2,
    "text_color": 256,
    "has_text_frame": 0,
    "block_color": 256,
    "block_scale_vector": [1.0, 1.0, 1.0],
    "block_rotation": 0.0,
    "block_connection_type": 0,
    "is_annotative": 0,
    "is_text_direction_negative": 0,
    "text_IPE_align": 0,
    "text_attachment_point": 1,
    "scale": 1.0,
}

MULTILEADER_CASES = [
    {
        "id": "load-r2007",
        "ty": "multileader",
        "dxftype": "MULTILEADER",
        "cls": "MultiLeader",
        "text": MULTILEADER_R2007,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "load-r2013",
        "ty": "multileader",
        "dxftype": "MULTILEADER",
        "cls": "MultiLeader",
        "text": MULTILEADER_R2013,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2013},
            {"op": "export", "writer_version": DXF2010},
        ],
    },
    {
        "id": "new-full",
        "ty": "multileader",
        "dxftype": "MULTILEADER",
        "cls": "MultiLeader",
        "text": None,
        "dxfattribs": FULL_SCALARS,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "mleader-synonym",
        "ty": "multileader",
        "dxftype": "MLEADER",
        "cls": "MLeader",
        "text": MLEADER_R2007,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
]

_CLS = {"MultiLeader": MultiLeader, "MLeader": MLeader}


def mleader_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "multileader",
        "dxftype": case["dxftype"],
        "marker": SUBCLASS_MARKER,
        "schema": mleader_schema(),
        "mapping": {str(k): v for k, v in merged_mleader_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBMLEADER_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_multileader_matches_python_oracle(tmp_path):
    for case in MULTILEADER_CASES:
        cls = _CLS[case["cls"]]
        assert_parity(
            [mleader_payload(case)],
            lambda c: mleader_session(cls, case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
