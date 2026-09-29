# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: MTEXT behavior evaluated against Rust.

Mirrors `test_225_mtext.py`: load/export (AcDbMText subclass, content
folded from 1/3 tags, 250-char chunk split on export), placement
(insert, char_height, width, rotation/text_direction, attachment
point), transform (direction-based char-height remap, inline-command
scaling), set_location. Python `MText` is the oracle. Column support
needs document objects and is out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.text import acdb_text_group_codes  # noqa: F401 (doc anchor)
from ezdxf.entities.mtext import MText, acdb_mtext, acdb_mtext_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

MTEXT_R2000 = """0
MTEXT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbMText
10
1.0
20
2.0
30
3.0
40
2.5
41
10.0
71
1
1
Hello World
7
Standard
11
1.0
21
0.0
31
0.0
"""

MTEXT_LONG = """0
MTEXT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbMText
10
0.0
20
0.0
30
0.0
40
2.5
71
1
3
""" + "A" * 250 + """
1
tail
7
Standard
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_mtext_codes = _merge_codes(acdb_entity_group_codes, acdb_mtext_group_codes)

MTEXT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "insert", "char_height", "width",
    "defined_height", "attachment_point", "flow_direction", "style",
    "extrusion", "text_direction", "rect_width", "rect_height", "rotation",
    "line_spacing_style", "line_spacing_factor",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBMTEXT_ATTRS = [
    "insert", "char_height", "width", "defined_height", "attachment_point",
    "flow_direction", "style", "extrusion", "text_direction", "rect_width",
    "rect_height", "rotation", "line_spacing_style", "line_spacing_factor",
]


def mtext_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_mtext)
    schema = {}
    for name in MTEXT_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
            "fix_one_line_text": "fix_text",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {"line_spacing_factor": "floatrange:0.25:4.0"}.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {
                "attachment_point": "attach:1:10",
                "flow_direction": "flow:1,3,5",
                "line_spacing_style": "linespace:1,2",
                "line_spacing_factor": "floatrange:0.25:4.0",
            }.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    # text is a callback: readable, not writeable. Dropped from the Rust
    # schema; the runner carries content in side storage like LWPOLYLINE
    # points.
    schema.pop("text", None)
    return schema


def mtext_session(text, dxfattribs, content, steps) -> list:
    if text is not None:
        entity = MText.from_text(text)
    else:
        entity = MText.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if content is not None:
            entity.text = content
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "char_height": freeze(entity.dxf.char_height),
                            "width": freeze(entity.dxf.get("width", None)),
                            "attachment_point": freeze(entity.dxf.attachment_point),
                            "text": entity.text,
                            "rotation": freeze(entity.get_rotation()),
                            "has_text_direction": entity.dxf.hasattr("text_direction"),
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
            elif op == "set_location":
                entity.set_location(
                    tuple(step["insert"]),
                    step.get("rotation"),
                    step.get("attachment_point"),
                )
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "rotation": freeze(entity.get_rotation()),
                            "attachment_point": freeze(entity.dxf.attachment_point),
                        }
                    }
                )
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "char_height": freeze(entity.dxf.char_height),
                            "text_direction": freeze(entity.dxf.text_direction),
                            "extrusion": freeze(entity.dxf.extrusion),
                            "text": entity.text,
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


MTEXT_CASES = [
    {
        "id": "load-r2000",
        "ty": "mtext",
        "text": MTEXT_R2000,
        "dxfattribs": None,
        "content": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-chunked",
        "ty": "mtext",
        "text": MTEXT_LONG,
        "dxfattribs": None,
        "content": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-placement",
        "ty": "mtext",
        "text": None,
        "dxfattribs": {"char_height": 5.0},
        "content": "placed",
        "steps": [
            {"op": "set_location", "insert": [2, 3, 0], "rotation": 45, "attachment_point": 5},
            {"op": "attrs"},
        ],
    },
    {
        "id": "transform-translate",
        "ty": "mtext",
        "text": None,
        "dxfattribs": {},
        "content": "moved",
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-scale-height",
        "ty": "mtext",
        "text": None,
        "dxfattribs": {"char_height": 2.5},
        "content": "scaled",
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def mtext_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "mtext",
        "dxftype": "MTEXT",
        "schema": mtext_schema(),
        "mapping": {str(k): v for k, v in merged_mtext_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbMText", "attrs": ACDBMTEXT_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "content": case["content"],
        "steps": case["steps"],
    }


def test_rust_mtext_matches_python_oracle(tmp_path):
    for case in MTEXT_CASES:
        assert_parity(
            [mtext_payload(case)],
            lambda c: mtext_session(case["text"], case["dxfattribs"], case["content"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
