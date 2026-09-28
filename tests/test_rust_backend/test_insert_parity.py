# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: INSERT block-reference behavior evaluated against Rust.

Mirrors `test_212_insert.py`: load/export (R12 + R2000 with the
AcDbBlockReference/AcDbMInsertBlock marker switch), scale/rotation/
extrusion placement, transform (orthogonal path + non-orthogonal
InsertTransformationError), translate. Python `Insert` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.insert import Insert, acdb_block_reference, merged_insert_group_codes
from ezdxf.lldxf.const import DXF12, DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3
from ezdxf.math.transformtools import InsertTransformationError

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

INSERT_R12 = """0
INSERT
5
0
8
0
2
BLOCKNAME
10
1.0
20
2.0
30
3.0
41
2.0
42
3.0
43
4.0
50
30.0
"""

INSERT_R2000 = """0
INSERT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbBlockReference
2
BLOCKNAME
10
1.0
20
2.0
30
3.0
41
2.0
42
3.0
43
4.0
50
30.0
70
2
71
3
44
5.0
45
6.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


INSERT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "attribs_follow", "name", "insert",
    "elevation", "xscale", "yscale", "zscale", "rotation", "column_count",
    "row_count", "column_spacing", "row_spacing", "extrusion",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBREF_ATTRS = [
    "name", "insert", "xscale", "yscale",
    "zscale", "rotation", "column_count", "row_count", "column_spacing",
    "row_spacing", "extrusion",
]


def insert_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_block_reference)
    schema = {}
    for name in INSERT_NAMES:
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
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            if name == "column_count":
                validator_name = "greater_zero"
            elif name == "row_count":
                validator_name = "greater_zero"
            elif name in ("xscale", "yscale", "zscale"):
                validator_name = "not_zero"
            elif name == "extrusion":
                validator_name = "not_null"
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


def insert_session(text, dxfattribs, steps) -> list:
    entity = Insert.from_text(text) if text is not None else Insert.new(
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
                            "name": freeze(entity.dxf.name),
                            "insert": freeze(entity.dxf.insert),
                            "xscale": freeze(entity.dxf.xscale),
                            "yscale": freeze(entity.dxf.yscale),
                            "zscale": freeze(entity.dxf.zscale),
                            "rotation": freeze(entity.dxf.rotation),
                            "column_count": freeze(entity.dxf.column_count),
                            "row_count": freeze(entity.dxf.row_count),
                            "column_spacing": freeze(entity.dxf.column_spacing),
                            "row_spacing": freeze(entity.dxf.row_spacing),
                            "extrusion": freeze(entity.dxf.extrusion),
                            "has_scaling": bool(entity.has_scaling),
                            "has_uniform_scaling": bool(entity.has_uniform_scaling),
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
                try:
                    entity.transform(Matrix44(step["matrix"]))
                except InsertTransformationError as e:
                    results.append({"error": type(e).__name__})
                    continue
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "xscale": freeze(entity.dxf.xscale),
                            "yscale": freeze(entity.dxf.yscale),
                            "zscale": freeze(entity.dxf.zscale),
                            "rotation": freeze(entity.dxf.rotation),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                entity.translate(*step["args"])
                results.append({"ok": {"insert": freeze(entity.dxf.insert)}})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


INSERT_CASES = [
    {
        "id": "load-r2000",
        "ty": "insert",
        "text": INSERT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-r12",
        "ty": "insert",
        "text": INSERT_R12,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "new-minsert-marker",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "column_count": 2, "row_count": 3},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 0, 0)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-uniform-scale",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK"},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
    {
        "id": "transform-rotate",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 1, 0)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.z_rotate(1.0)]},
        ],
    },
    {
        "id": "transform-shear-fails",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK"},
        "steps": [
            {"op": "transform", "matrix": [1, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]},
        ],
    },
    {
        "id": "transform-shear-with-insert-fails",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 2, 3)},
        "steps": [
            {"op": "transform", "matrix": [1, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]},
        ],
    },
    {
        "id": "transform-mirror-x",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 2, 3)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(-1, 1, 1)]},
        ],
    },
    {
        "id": "transform-nonuniform-scale",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 2, 3)},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 3, 4)]},
        ],
    },
    {
        "id": "translate-ocs",
        "ty": "insert",
        "text": None,
        "dxfattribs": {"name": "BLK", "insert": (1, 0, 0)},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
]


def insert_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "insert",
        "dxftype": "INSERT",
        "schema": insert_schema(),
        "mapping": {str(k): v for k, v in merged_insert_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbBlockReference", "attrs": ACDBREF_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_insert_matches_python_oracle(tmp_path):
    for case in INSERT_CASES:
        assert_parity(
            [insert_payload(case)],
            lambda c: insert_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
