# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BLOCK / ENDBLK / SEQEND behavior evaluated against Rust.

- BLOCK (AcDbBlockBegin: name/flags/base_point forced, internal
  (3, name) mirror, xref_path forced even when empty, description
  optional + R2000-gated, paperspace presence-gated hardcoded
  (67, 1); R12 swaps *Model_Space <-> $Model_Space, no markers).
- ENDBLK (AcDbBlockEnd marker only + layer; same paperspace quirk).
- SEQEND (no extra marker: base + full AcDbEntity gfx attrs in the
  fixed oracle order).
All three are DXF12 with no gate; missing handles never raise.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.block import Block, EndBlk, acdb_block_begin
from ezdxf.entities.block import acdb_entity as block_acdb_entity
from ezdxf.entities.dxfgfx import SeqEnd, acdb_entity
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

BLOCK_TEXT = """0
BLOCK
5
ABBA
330
0
8
0
2
MyBlk
70
4
10
1.0
20
2.0
30
3.0
3
MyBlk
1
PATH/X.DWG
100
AcDbEntity
100
AcDbBlockBegin
"""

ENDBLK_TEXT = """0
ENDBLK
5
ABBA
330
0
8
Walls
100
AcDbEntity
100
AcDbBlockEnd
"""

SEQEND_TEXT = """0
SEQEND
5
ABBA
330
0
8
0
100
AcDbEntity
"""

BLOCK_ATTRS = ["layer", "paperspace", "name", "description", "flags", "base_point", "xref_path"]
ENDBLK_ATTRS = ["layer", "paperspace"]
SEQEND_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _schema(subclasses, names) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer_kind, fixer_kind
        )
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def block_session(cls, attr_names, text, steps) -> list:
    entity = cls.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in attr_names:
                    if name == "name":
                        view[name] = entity.dxf.get("name", None)
                    elif name == "paperspace":
                        view[name] = (
                            entity.dxf.get("paperspace", None)
                            if entity.dxf.hasattr("paperspace")
                            else None
                        )
                    else:
                        view[name] = _freeze(entity.dxf.get(name, None))
                view["has_paperspace"] = entity.dxf.hasattr("paperspace")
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


BLOCK_CASES = [
    {
        "id": "load-block",
        "ty": "block",
        "dxftype": "BLOCK",
        "text": BLOCK_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "block-r12",
        "ty": "block",
        "dxftype": "BLOCK",
        "text": BLOCK_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-endblk",
        "ty": "endblk",
        "dxftype": "ENDBLK",
        "text": ENDBLK_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "endblk-r12",
        "ty": "endblk",
        "dxftype": "ENDBLK",
        "text": ENDBLK_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-seqend",
        "ty": "seqend",
        "dxftype": "SEQEND",
        "text": SEQEND_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "seqend-r12",
        "ty": "seqend",
        "dxftype": "SEQEND",
        "text": SEQEND_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def obj_payload(case: dict) -> dict:
    from ezdxf.entities.block import acdb_block_begin_group_codes
    from ezdxf.entities.block import acdb_entity_group_codes as block_entity_codes
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes as gfx_codes

    ty = case["ty"]
    if ty == "block":
        schema = _schema([block_acdb_entity, acdb_block_begin], ["handle", "owner"] + BLOCK_ATTRS)
        codes = _merge_codes(acdb_block_begin_group_codes, block_entity_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer", "paperspace"]},
            {"marker": "AcDbBlockBegin", "attrs": ["name", "description", "flags", "base_point", "xref_path"]},
        ]
        attrs = BLOCK_ATTRS
    elif ty == "endblk":
        schema = _schema([block_acdb_entity], ["handle", "owner"] + ENDBLK_ATTRS)
        codes = _merge_codes(block_entity_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ["layer", "paperspace"]},
            {"marker": "AcDbBlockEnd", "attrs": []},
        ]
        attrs = ENDBLK_ATTRS
    else:
        schema = _schema([acdb_entity], ["handle", "owner"] + SEQEND_ATTRS)
        codes = _merge_codes(gfx_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": SEQEND_ATTRS},
        ]
        attrs = SEQEND_ATTRS
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": {str(k): v for k, v in codes.items()},
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": None,
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    cls = {"block": Block, "endblk": EndBlk, "seqend": SeqEnd}[case["ty"]]
    attrs = {"block": BLOCK_ATTRS, "endblk": ENDBLK_ATTRS, "seqend": SEQEND_ATTRS}[case["ty"]]
    return block_session(cls, attrs, case["text"], case["steps"])


def test_rust_blockseq_match_oracle(tmp_path):
    for case in BLOCK_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
