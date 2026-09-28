# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LWPOLYLINE graphic-entity behavior evaluated against Rust.

Mirrors `test_220_lwpolyline_1.py`: load/export (incl. empty-polyline
export skip), packed vertex storage (from_tags/dxftags round-trip),
count callback, flags/width predicates, missing-subclass structure
error, transform incl. bulge paths. Python `LWPolyline` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.lwpolyline import (
    LWPolyline, acdb_lwpolyline, acdb_lwpolyline_group_codes,
    LWPolylinePoints,
)
from ezdxf.entities.dxfgfx import acdb_entity_group_codes
from ezdxf.lldxf.attributes import merge_group_code_mappings

merged_lwpolyline_group_codes = merge_group_code_mappings(
    acdb_entity_group_codes, acdb_lwpolyline_group_codes
)
from ezdxf.lldxf.const import DXF2000, DXFStructureError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3
from ezdxf.math.transformtools import NonUniformScalingError

from ._bridge import assert_parity
from ._tags import freeze_tags, thaw_all


def freeze_scalar(value):
    import numpy as np

    if isinstance(value, np.floating):
        return float(value)
    if isinstance(value, np.integer):
        return int(value)
    return value

MATH_PKG = "dxf-math"
MATH_BIN = "vec3_fixture_runner"
ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

LWPOLYLINE = """0
LWPOLYLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbPolyline
90
0
70
0
43
0.0
"""

LWPOLYLINE_ERR = """0
LWPOLYLINE
5
0
330
0
100
AcDbEntity
8
0
"""

LW_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "elevation",
    "thickness", "flags", "const_width", "extrusion",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

# Export payload order mirrors the oracle export_entity order (count,
# flags, scalars, extrusion). count has no schema entry: the runner
# strips it and splices count_tag after the AcDbPolyline marker, then
# vertices before extrusion.
LW_ATTRS = ["count", "flags", "const_width", "elevation", "thickness", "extrusion"]
LW_EXPORT_ATTRS = ["count", "flags", "const_width", "elevation", "thickness", "extrusion"]


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def lw_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_lwpolyline)
    schema = {}
    for name in LW_NAMES:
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
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    # count is a callback attribute: readable, not writeable. The Rust
    # schema has no callback kind, so drop it — the runner reports count
    # from packed storage length, like the oracle getter.
    schema.pop("count", None)
    return schema


def lw_session(text, dxfattribs, points, steps) -> list:
    if text is not None:
        try:
            entity = LWPolyline.from_text(text)
        except DXFStructureError as e:
            # Construction itself failed: every step would see the same
            # error, so repeat it per step like the runner does.
            return [{"error": type(e).__name__} for _ in steps]
    else:
        entity = LWPolyline.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        for p in points or []:
            entity.append(p)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "layer": freeze(entity.dxf.layer),
                            "count": freeze(entity.dxf.count),
                            "const_width": freeze(entity.dxf.const_width),
                            "flags": freeze(entity.dxf.flags),
                            "elevation": freeze(entity.dxf.elevation),
                            "closed": bool(entity.closed),
                            "has_arc": bool(entity.has_arc),
                            "has_width": bool(entity.has_width),
                            "len": len(entity),
                        }
                    }
                )
            elif op == "points":
                results.append({"ok": [[float(v) for v in p] for p in entity.get_points("xyseb")]})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                # freeze_tags keeps DXFVertex packed; numpy scalars in
                # width/bulge tags normalize to plain floats for JSON.
                results.append(
                    {
                        "ok": [
                            [t[0], t[1], freeze_scalar(t[2])]
                            for t in freeze_tags(collector.tags)
                        ]
                    }
                )
            elif op == "append":
                results.append({"ok": None})
                # append happens on a fresh entity below; placeholder
                raise AssertionError("append must run at construction")
            elif op == "transform":
                try:
                    entity.transform(Matrix44(step["matrix"]))
                except NonUniformScalingError as e:
                    results.append({"error": type(e).__name__})
                    continue
                results.append(
                    {
                        "ok": {
                            "points": [[float(v) for v in p] for p in entity.get_points("xyseb")],
                            "elevation": freeze(entity.dxf.elevation),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


LW_CASES = [
    {
        "id": "load-empty",
        "ty": "lwpolyline",
        "text": LWPOLYLINE,
        "dxfattribs": None,
        "points": None,
        "steps": [{"op": "attrs"}, {"op": "points"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "missing-subclass",
        "ty": "lwpolyline",
        "text": LWPOLYLINE_ERR,
        "dxfattribs": None,
        "points": None,
        "steps": [{"op": "attrs"}, {"op": "points"}],
    },
    {
        "id": "packed-points",
        "ty": "lwpolyline",
        "text": None,
        "dxfattribs": {"flags": 1},
        "points": [[1, 2, 0.1, 0.2, 0.5], [3, 4]],
        "steps": [{"op": "attrs"}, {"op": "points"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-uniform",
        "ty": "lwpolyline",
        "text": None,
        "dxfattribs": {},
        "points": [[0, 0], [1, 0, 0, 0, 0.5]],
        "steps": [
            {
                "op": "transform",
                "matrix": [float(v) for v in Matrix44.chain(Matrix44.scale(2, 2, 2), Matrix44.translate(1, 1, 1))],
            },
        ],
    },
    {
        "id": "transform-nonuniform-bulge",
        "ty": "lwpolyline",
        "text": None,
        "dxfattribs": {},
        "points": [[0, 0, 0, 0, 0.5], [1, 0]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 3, 1)]},
        ],
    },
]


def lw_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "lwpolyline",
        "dxftype": "LWPOLYLINE",
        "schema": lw_schema(),
        "mapping": {str(k): v for k, v in merged_lwpolyline_group_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbPolyline", "attrs": LW_EXPORT_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "points": case["points"],
        "steps": case["steps"],
    }


def test_rust_lwpolyline_matches_python_oracle(tmp_path):
    for case in LW_CASES:
        assert_parity(
            [lw_payload(case)],
            lambda c: lw_session(case["text"], case["dxfattribs"], case["points"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
