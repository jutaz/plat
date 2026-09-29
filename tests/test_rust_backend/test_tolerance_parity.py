# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TOLERANCE behavior evaluated against Rust.

Mirrors `test_238_tolerance.py` (scoped): load/export (AcDbFcf
subclass), dimstyle/content/insert/extrusion/x_axis_vector, transform
(WCS insert, direction remaps). Python `Tolerance` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.tolerance import Tolerance, acdb_tolerance, acdb_tolerance_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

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


merged_tolerance_codes = _merge_codes(acdb_entity_group_codes, acdb_tolerance_group_codes)

TOLERANCE_R2000 = """0
TOLERANCE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbFcf
3
Standard
10
1.0
20
2.0
30
3.0
1
{\\FgdtTT;\\S+0.05^-0.02;}
11
1.0
21
0.0
31
0.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


TOLERANCE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "dimstyle", "insert", "content",
    "extrusion", "x_axis_vector",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBFCF_ATTRS = ["dimstyle", "insert", "content", "extrusion", "x_axis_vector"]


def tolerance_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_tolerance)
    schema = {}
    for name in TOLERANCE_NAMES:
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


def tolerance_session(text, dxfattribs, steps) -> list:
    entity = Tolerance.from_text(text) if text is not None else Tolerance.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "dimstyle": freeze(entity.dxf.dimstyle),
                            "insert": freeze(entity.dxf.insert),
                            "content": freeze(entity.dxf.content),
                            "extrusion": freeze(entity.dxf.extrusion),
                            "x_axis_vector": freeze(entity.dxf.x_axis_vector),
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
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "x_axis_vector": freeze(entity.dxf.x_axis_vector),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


TOLERANCE_CASES = [
    {
        "id": "load-r2000",
        "ty": "tolerance",
        "text": TOLERANCE_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-defaults",
        "ty": "tolerance",
        "text": None,
        "dxfattribs": {"content": "hello"},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-rotate",
        "ty": "tolerance",
        "text": None,
        "dxfattribs": {"insert": [1, 0, 0]},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.z_rotate(1.0)]},
        ],
    },
]


def tolerance_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "tolerance",
        "dxftype": "TOLERANCE",
        "schema": tolerance_schema(),
        "mapping": {str(k): v for k, v in merged_tolerance_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbFcf", "attrs": ACDBFCF_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_tolerance_matches_python_oracle(tmp_path):
    for case in TOLERANCE_CASES:
        assert_parity(
            [tolerance_payload(case)],
            lambda c: tolerance_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
