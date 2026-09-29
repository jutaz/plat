# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ACAD_TABLE behavior evaluated against Rust.

Scoped to ACAD_TABLE as resolved by the factory: `AcadTableBlockContent`
(a DXFTagStorage graphic entity). Subclasses 2+ (AcDbBlockReference +
AcDbTable, incl. all cell data) ride through as opaque side storage
(verbatim triples); only base + AcDbEntity load into the namespace.
Fresh entities carry no subclasses (dxf ns holds validated attrs but
export writes raw tags only). No transform (oracle raises
NotImplementedError), no virtual entities/block content (need documents).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.acad_table import AcadTableBlockContent
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_table_codes = _merge_codes(acdb_entity_group_codes)

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

TABLE_NAMES = ["handle", "owner"] + ENTITY_ATTRS


def table_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity)
    schema = {}
    for name in TABLE_NAMES:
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
        default = dxfattrib.default
        if hasattr(default, "x"):
            default = [default.x, default.y] + (
                [default.z] if hasattr(default, "z") else []
            )
        schema[name] = {
            "code": dxfattrib.code,
            "default": default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


ACAD_TABLE_TEXT = """0
ACAD_TABLE
5
ABBA
330
0
100
AcDbEntity
8
0
100
AcDbBlockReference
2
*T1
10
1.0
20
2.0
30
3.0
100
AcDbTable
280
0
342
AA
343
BB
11
0.0
21
1.0
31
0.0
90
7
91
2
92
3
93
0
94
0
95
0
96
0
171
1
172
0
173
1
1
cell-a
1
cell-b
"""


def table_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = AcadTableBlockContent.from_text(text)
    else:
        entity = AcadTableBlockContent.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                raw = [freeze_tags(s) for s in entity.xtags.subclasses[2:]]
                results.append(
                    {
                        "ok": {
                            "layer": entity.dxf.get("layer", None),
                            "raw": raw,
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


ACAD_TABLE_CASES = [
    {
        "id": "load-table",
        "ty": "acad_table",
        "dxftype": "ACAD_TABLE",
        "text": ACAD_TABLE_TEXT,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
        ],
    },
    {
        "id": "new-fresh",
        "ty": "acad_table",
        "dxftype": "ACAD_TABLE",
        "text": None,
        "dxfattribs": {"geometry": "*T1", "n_rows": 2, "n_cols": 3},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
        ],
    },
]


def table_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "acad_table",
        "dxftype": case["dxftype"],
        "schema": table_schema(),
        "mapping": {str(k): v for k, v in merged_table_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_acad_table_matches_python_oracle(tmp_path):
    for case in ACAD_TABLE_CASES:
        assert_parity(
            [table_payload(case)],
            lambda c: table_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
