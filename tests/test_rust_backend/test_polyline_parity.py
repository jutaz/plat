# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: POLYLINE + VERTEX behavior evaluated against Rust.

Scoped to 2D/3D polylines: load/export (AcDb2dPolyline/AcDb3dPolyline
mode marker, 66 vertices-follow flag, linked VERTEX + SEQEND
sub-entities), vertex attributes (location, widths, bulge), closed
flag, transform (2D OCS path with bulge gate, 3D vertex delegation).
Python `Polyline`/`DXFVertex` are the oracle. Meshes, faces, explode,
and audit paths are out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.polyline import (
    Polyline, DXFVertex, acdb_polyline, acdb_polyline_group_codes,
    acdb_vertex, acdb_vertex_group_codes,
    merged_polyline_group_codes, merged_vertex_group_codes,
)
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3
from ezdxf.math.transformtools import NonUniformScalingError

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

POLYLINE_2D = """0
POLYLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDb2dPolyline
66
1
10
0.0
20
0.0
30
0.0
70
1
0
VERTEX
5
0
330
0
100
AcDbEntity
8
0
100
AcDbVertex
100
AcDb2dVertex
10
0.0
20
0.0
30
0.0
0
VERTEX
5
0
330
0
100
AcDbEntity
8
0
100
AcDbVertex
100
AcDb2dVertex
10
4.0
20
0.0
30
0.0
42
0.5
0
SEQEND
5
0
330
0
"""

POLYLINE_3D = """0
POLYLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDb3dPolyline
66
1
10
0.0
20
0.0
30
0.0
70
8
0
VERTEX
5
0
330
0
100
AcDbEntity
8
0
100
AcDbVertex
100
AcDb3dPolylineVertex
10
1.0
20
2.0
30
3.0
0
SEQEND
5
0
330
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


POLYLINE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "elevation", "flags",
    "default_start_width", "default_end_width", "m_count", "n_count",
    "m_smooth_density", "n_smooth_density", "smooth_type", "thickness",
    "extrusion",
]

VERTEX_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "location", "start_width",
    "end_width", "bulge", "flags", "tangent",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBPOLYLINE_ATTRS = [
    "elevation", "flags", "default_start_width", "default_end_width",
    "m_count", "n_count", "m_smooth_density", "n_smooth_density",
    "smooth_type", "thickness", "extrusion",
]

ACDBVERTEX_ATTRS = [
    "location", "start_width", "end_width", "bulge", "flags", "tangent",
]


def polyline_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_polyline)
    schema = {}
    for name in POLYLINE_NAMES:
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
        if validator_name in ("is_not_negative", "is_greater_or_equal_zero"):
            validator_name = "not_negative"
        elif validator_name == "_validator":
            validator_name = {
                "smooth_type": "smooth:0,5,6,8",
                "m_count": "not_negative",
                "n_count": "not_negative",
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
    return schema


def vertex_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_vertex)
    schema = {}
    for name in VERTEX_NAMES:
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


def vertex_json(v) -> dict:
    dxf = v.dxf
    return {
        "location": freeze(dxf.location),
        "bulge": freeze(dxf.get("bulge", 0)),
        "flags": freeze(dxf.flags),
        "start_width": freeze(dxf.get("start_width", 0)),
    }


def polyline_session(text, dxfattribs, vertices, steps) -> list:
    if text is not None:
        entity = Polyline.from_text(text)
    else:
        entity = Polyline.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        for v in vertices or []:
            entity.append_vertex(tuple(v[:3]), dxfattribs={
                k: val for k, val in zip(("start_width", "end_width", "bulge"), v[3:]) if val
            })
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "flags": freeze(entity.dxf.flags),
                            "closed": bool(entity.is_closed),
                            "mode": entity.get_mode(),
                            "n_vertices": len(entity.vertices),
                            "has_arc": bool(entity.has_arc),
                        }
                    }
                )
            elif op == "vertices":
                results.append({"ok": [vertex_json(v) for v in entity.vertices]})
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
                except NonUniformScalingError as e:
                    results.append({"error": type(e).__name__})
                    continue
                results.append(
                    {
                        "ok": {
                            "vertices": [vertex_json(v) for v in entity.vertices],
                            "elevation": freeze(entity.dxf.elevation),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


POLYLINE_CASES = [
    {
        "id": "load-2d",
        "ty": "polyline",
        "text": POLYLINE_2D,
        "dxfattribs": None,
        "vertices": None,
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-3d",
        "ty": "polyline",
        "text": POLYLINE_3D,
        "dxfattribs": None,
        "vertices": None,
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-2d-widths",
        "ty": "polyline",
        "text": None,
        "dxfattribs": {"flags": 1},
        "vertices": [[0, 0, 0, 0.1, 0.2, 0.5], [4, 0, 0]],
        "steps": [{"op": "attrs"}, {"op": "vertices"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate-2d",
        "ty": "polyline",
        "text": None,
        "dxfattribs": {},
        "vertices": [[0, 0, 0], [1, 1, 0]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-nonuniform-bulge-fails",
        "ty": "polyline",
        "text": None,
        "dxfattribs": {},
        "vertices": [[0, 0, 0, 0, 0, 0.5], [1, 0, 0]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 3, 1)]},
        ],
    },
    {
        "id": "transform-scale-3d",
        "ty": "polyline",
        "text": None,
        "dxfattribs": {"flags": 8},
        "vertices": [[1, 2, 3], [4, 5, 6]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def polyline_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "polyline",
        "dxftype": "POLYLINE",
        "schema": polyline_schema(),
        "vertex_schema": vertex_schema(),
        "mapping": {str(k): v for k, v in merged_polyline_group_codes.items()},
        "vertex_mapping": {str(k): v for k, v in merged_vertex_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDb2dPolyline", "attrs": ACDBPOLYLINE_ATTRS},
        ],
        "vertex_subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbVertex", "attrs": ACDBVERTEX_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "vertices": case["vertices"],
        "steps": case["steps"],
    }


def test_rust_polyline_matches_python_oracle(tmp_path):
    for case in POLYLINE_CASES:
        assert_parity(
            [polyline_payload(case)],
            lambda c: polyline_session(case["text"], case["dxfattribs"], case["vertices"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
