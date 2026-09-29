# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: TABLE head / ARC_DIMENSION / LARGE_RADIAL_DIMENSION vs Rust.

- TABLE head (TableHead: name from base code 2, count forced 0;
  R2000+ writes handle/owner/markers, R12 writes name + count only,
  missing handle is AssertionError).
- ARC_DIMENSION (AcDbDimension + AcDbArcDimension; codes 41/70/71
  collide across the two subclasses so load is per-subclass; dimtype
  versioned |5 pre-R2018 / |8 R2018+; R2000 gate).
- LARGE_RADIAL_DIMENSION (AcDbDimension + AcDbRadialDimensionLarge,
  no collisions, no dimtype versioning; R2004 gate).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dimension import (
    ArcDimension,
    RadialDimensionLarge,
    acdb_arc_dimension,
    acdb_arc_dimension_group_codes,
    acdb_dimension,
    acdb_dimension_group_codes,
    acdb_radial_dimension_large,
    acdb_radial_dimension_large_group_codes,
)
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.solid import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.table import TableHead, acdb_symbol_table
from ezdxf.lldxf.const import (
    DXF12,
    DXF2007,
    DXF2013,
    DXF2018,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

TABLE_TEXT = """0
TABLE
2
VPORT
5
30
330
0
100
AcDbSymbolTable
70
5
"""

TABLE_DIMSTYLE_TEXT = """0
TABLE
2
DIMSTYLE
5
30
330
0
100
AcDbSymbolTable
70
5
"""

ARC_TEXT = """0
ARC_DIMENSION
5
ABBA
330
0
100
AcDbEntity
8
0
100
AcDbDimension
1
t
70
32
100
AcDbArcDimension
13
1.0
23
2.0
33
3.0
40
10.0
41
90.0
70
1
71
0
"""

LRD_TEXT = """0
LARGE_RADIAL_DIMENSION
5
ABBA
330
0
100
AcDbEntity
8
0
100
AcDbDimension
1
x
70
4
100
AcDbRadialDimensionLarge
13
1.0
23
2.0
33
0.0
40
5.0
"""

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]
DIM_ATTRS = [
    "version", "geometry", "dimstyle", "defpoint", "text_midpoint",
    "insert", "dimtype", "attachment_point", "line_spacing_style",
    "line_spacing_factor", "actual_measurement", "unknown1",
    "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
    "text_rotation", "horizontal_direction", "extrusion",
]
ARC_ATTRS = [
    "defpoint2", "defpoint3", "defpoint4", "start_angle", "end_angle",
    "is_partial", "has_leader", "leader_point1", "leader_point2",
]
LRD_ATTRS = ["chord_point", "override_center", "jog_point", "unknown2"]

DIM_REMAP = {
    "attachment_point": "valign:0:10",
    "line_spacing_style": "linespace2:1:3",
    "line_spacing_factor": "floatrange:0.25:4.0",
}


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _schema(subclasses, names, remap=None) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "fix_integer_bool": "int_bool",
            "fit_into_float_range": "floatrange:0.25:4.0",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = "floatrange:0.25:4.0"
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = (remap or {}).get(name, validator_name)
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


def table_session(text, steps) -> list:
    entity = TableHead.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "name": entity.dxf.get("name", None),
                            "count": entity.dxf.get("count", None),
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
        except (ValueError, TypeError, AttributeError, AssertionError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


def dim_session(cls, attr_names, text, steps) -> list:
    entity = cls.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            name: _freeze(entity.dxf.get(name, None))
                            for name in attr_names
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


DIM_CASES = [
    {
        "id": "load-table",
        "ty": "tablehead",
        "dxftype": "TABLE",
        "text": TABLE_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "table-dimstyle-marker",
        "ty": "tablehead",
        "dxftype": "TABLE",
        "text": TABLE_DIMSTYLE_TEXT,
        "steps": [{"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "table-r12",
        "ty": "tablehead",
        "dxftype": "TABLE",
        "text": TABLE_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-arcdim",
        "ty": "arcdim",
        "dxftype": "ARC_DIMENSION",
        "text": ARC_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "arcdim-r2013",
        "ty": "arcdim",
        "dxftype": "ARC_DIMENSION",
        "text": ARC_TEXT,
        "steps": [{"op": "export", "writer_version": DXF2013}],
    },
    {
        "id": "arcdim-r2018",
        "ty": "arcdim",
        "dxftype": "ARC_DIMENSION",
        "text": ARC_TEXT,
        "steps": [{"op": "export", "writer_version": DXF2018}],
    },
    {
        "id": "arcdim-below-gate",
        "ty": "arcdim",
        "dxftype": "ARC_DIMENSION",
        "text": ARC_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-largeradial",
        "ty": "largeradial",
        "dxftype": "LARGE_RADIAL_DIMENSION",
        "text": LRD_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "largeradial-below-gate",
        "ty": "largeradial",
        "dxftype": "LARGE_RADIAL_DIMENSION",
        "text": LRD_TEXT,
        "steps": [{"op": "export", "writer_version": DXF2007}],
    },
]


def obj_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "tablehead":
        schema = _schema([acdb_symbol_table], ["handle", "owner", "count"])
        # name is not a DXFAttr: loaded manually from base code 2.
        schema["name"] = {
            "code": 2,
            "default": None,
            "optional": False,
            "xtype": None,
            "validator": None,
            "fixer": None,
            "dxfversion": "AC1009",
        }
        codes = {2: "name", 70: "count"}
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSymbolTable", "attrs": ["count"]},
        ]
    elif ty == "arcdim":
        schema = _schema(
            [acdb_entity, acdb_dimension, acdb_arc_dimension],
            ENTITY_ATTRS + DIM_ATTRS + ARC_ATTRS,
            remap=DIM_REMAP,
        )
        codes = _merge_codes(
            acdb_entity_group_codes,
            acdb_dimension_group_codes,
            acdb_arc_dimension_group_codes,
        )
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbDimension", "attrs": DIM_ATTRS},
            {"marker": "AcDbArcDimension", "attrs": ARC_ATTRS},
        ]
    else:
        schema = _schema(
            [acdb_entity, acdb_dimension, acdb_radial_dimension_large],
            ENTITY_ATTRS + DIM_ATTRS + LRD_ATTRS,
            remap=DIM_REMAP,
        )
        codes = _merge_codes(
            acdb_entity_group_codes,
            acdb_dimension_group_codes,
            acdb_radial_dimension_large_group_codes,
        )
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbDimension", "attrs": DIM_ATTRS},
            {"marker": "AcDbRadialDimensionLarge", "attrs": LRD_ATTRS},
        ]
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
    if case["ty"] == "tablehead":
        return table_session(case["text"], case["steps"])
    if case["ty"] == "arcdim":
        return dim_session(
            ArcDimension, ENTITY_ATTRS + DIM_ATTRS + ARC_ATTRS,
            case["text"], case["steps"],
        )
    return dim_session(
        RadialDimensionLarge, ENTITY_ATTRS + DIM_ATTRS + LRD_ATTRS,
        case["text"], case["steps"],
    )


def test_rust_tabledim_match_oracle(tmp_path):
    for case in DIM_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
