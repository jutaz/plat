# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DIMENSION behavior evaluated against Rust.

Scoped to dimtype 0 (linear) and 1 (aligned): load/export (R2000 with
AcDbDimension + AcDbAlignedDimension + empty AcDbRotatedDimension),
defpoint/angle attributes, transform (OCS/WCS split). Python
`Dimension` is the oracle. Angular/diameter/radius/ordinate types,
rendering, and override machinery need heavier support and are out of
scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.dimension import (
    Dimension, acdb_dimension, acdb_dimension_group_codes,
    acdb_dimension_dummy, acdb_dimension_dummy_group_codes,
)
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


merged_dimension_codes = _merge_codes(
    acdb_entity_group_codes, acdb_dimension_group_codes, acdb_dimension_dummy_group_codes
)

DIM_LINEAR_R2000 = """0
DIMENSION
5
0
330
0
100
AcDbEntity
8
0
100
AcDbDimension
2
*D1
3
Standard
10
0.0
20
0.0
30
0.0
11
5.0
21
5.0
31
0.0
70
32
71
5
42
10.0
1
<>
100
AcDbAlignedDimension
13
0.0
23
0.0
33
0.0
14
10.0
24
0.0
34
0.0
50
0.0
100
AcDbRotatedDimension
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


DIMENSION_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "version", "geometry", "dimstyle",
    "defpoint", "text_midpoint", "insert", "dimtype", "attachment_point",
    "line_spacing_style", "line_spacing_factor", "actual_measurement",
    "unknown1", "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
    "text_rotation", "horizontal_direction", "extrusion", "defpoint2",
    "defpoint3", "angle", "defpoint4", "leader_length", "defpoint5",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBDIM_ATTRS = [
    "version", "geometry", "dimstyle", "defpoint", "text_midpoint",
    "insert", "dimtype", "attachment_point", "line_spacing_style",
    "line_spacing_factor", "actual_measurement", "unknown1",
    "flip_arrow_1", "flip_arrow_2", "text", "oblique_angle",
    "text_rotation", "horizontal_direction", "extrusion",
]

ACDBALIGNED_ATTRS = ["defpoint2", "defpoint3", "angle"]


def dimension_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_dimension, acdb_dimension_dummy)
    schema = {}
    for name in DIMENSION_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
            "fix_one_line_text": "fix_text",
            "fix_integer_bool": "int_bool",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {"line_spacing_factor": "floatrange:0.25:4.0"}.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {
                "attachment_point": "valign:0:10",
                "line_spacing_style": "linespace2:1:3",
                "line_spacing_factor": "floatrange:0.25:4.0",
            }.get(name, validator_name)
        elif validator_name == "fix_integer_bool":
            # fix_integer_bool is a fixer-shaped validator name; the Rust
            # side treats unknown fixer names leniently only for known
            # validators — map to the bool validator explicitly below.
            pass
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


def dimension_session(text, dxfattribs, steps) -> list:
    entity = Dimension.from_text(text) if text is not None else Dimension.new(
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
                            "geometry": freeze(entity.dxf.get("geometry", None)),
                            "dimstyle": freeze(entity.dxf.dimstyle),
                            "dimtype": freeze(entity.dxf.dimtype),
                            "bare_dimtype": entity.dimtype,
                            "defpoint": freeze(entity.dxf.defpoint),
                            "defpoint2": freeze(entity.dxf.get("defpoint2", None)),
                            "defpoint3": freeze(entity.dxf.get("defpoint3", None)),
                            "angle": freeze(entity.dxf.get("angle", None)),
                            "text": freeze(entity.dxf.get("text", None)),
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
                            "defpoint": freeze(entity.dxf.defpoint),
                            "defpoint2": freeze(entity.dxf.get("defpoint2", None)),
                            "defpoint3": freeze(entity.dxf.get("defpoint3", None)),
                            "text_midpoint": freeze(entity.dxf.text_midpoint),
                            "angle": freeze(entity.dxf.get("angle", None)),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


DIMENSION_CASES = [
    {
        "id": "load-linear",
        "ty": "dimension",
        "text": DIM_LINEAR_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-aligned",
        "ty": "dimension",
        "text": None,
        "dxfattribs": {
            "geometry": "*D2", "dimtype": 1,
            "defpoint": [0, 0, 0], "defpoint2": [0, 5, 0], "defpoint3": [10, 5, 0],
        },
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "dimension",
        "text": None,
        "dxfattribs": {
            "geometry": "*D3", "dimtype": 0,
            "defpoint": [0, 0, 0], "defpoint2": [0, 5, 0], "defpoint3": [10, 5, 0],
            "text_midpoint": [5, 2, 0],
        },
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-rotated-text",
        "ty": "dimension",
        "text": None,
        "dxfattribs": {
            "geometry": "*D4", "dimtype": 0, "angle": 30.0, "text_rotation": 15.0,
            "defpoint": [0, 0, 0], "defpoint2": [0, 5, 0], "defpoint3": [10, 5, 0],
            "text_midpoint": [5, 2, 0],
        },
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.z_rotate(1.0)]},
        ],
    },
]


def dimension_payload(case: dict) -> dict:
    dimtype = (case["dxfattribs"] or {}).get("dimtype", 0) if case["text"] is None else 0
    sub_markers = ["AcDbAlignedDimension"]
    if dimtype == 0:
        sub_markers.append("AcDbRotatedDimension")
    subclasses = [
        {"marker": None, "attrs": []},
        {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
        {"marker": "AcDbDimension", "attrs": ACDBDIM_ATTRS},
    ]
    for marker in sub_markers:
        # The empty AcDbRotatedDimension marker carries no attributes.
        attrs = [] if marker == "AcDbRotatedDimension" else ACDBALIGNED_ATTRS
        subclasses.append({"marker": marker, "attrs": attrs})
    return {
        "id": case["id"],
        "ty": "dimension",
        "dxftype": "DIMENSION",
        "schema": dimension_schema(),
        "mapping": {str(k): v for k, v in merged_dimension_codes.items()},
        "subclasses": subclasses,
        "dimtype": dimtype,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_dimension_matches_python_oracle(tmp_path):
    for case in DIMENSION_CASES:
        assert_parity(
            [dimension_payload(case)],
            lambda c: dimension_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
