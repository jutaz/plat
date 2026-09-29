# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: WIPEOUT behavior evaluated against Rust.

Scoped to the WIPEOUT entity: same shape as IMAGE (ImageBase oracle,
AcDbWipeout subclass, 14-tag boundary path side storage, callback 91
count), insert/u/v placement, transform (WCS insert + direction
remaps). Python `Wipeout` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.image import (
    Wipeout,
    acdb_image_group_codes,
    acdb_wipeout,
)
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbWipeout"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_wipeout_codes = _merge_codes(acdb_entity_group_codes, acdb_image_group_codes)

WIPEOUT_R2000 = """0
WIPEOUT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbWipeout
90
0
10
1.0
20
2.0
30
0.0
11
4.0
21
0.0
31
0.0
12
0.0
22
3.0
32
0.0
13
4
23
3
340
0
70
7
280
1
281
50
282
50
283
0
360
0
71
1
91
4
14
-0.5
24
-0.5
14
0.5
24
-0.5
14
0.5
24
0.5
14
-0.5
24
0.5
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


WIPEOUT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "class_version", "insert",
    "u_pixel", "v_pixel", "image_size", "image_def_handle", "flags",
    "clipping", "brightness", "contrast", "fade",
    "image_def_reactor_handle", "clipping_boundary_type", "clip_mode",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBWIPEOUT_ATTRS = [
    "class_version", "insert", "u_pixel", "v_pixel", "image_size",
    "image_def_handle", "flags", "clipping", "brightness", "contrast",
    "fade", "image_def_reactor_handle", "clipping_boundary_type",
    "clip_mode",
]


def wipeout_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_wipeout)
    schema = {}
    for name in WIPEOUT_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {
                "brightness": "pctrange:0:101",
                "contrast": "pctrange:0:101",
                "fade": "pctrange:0:101",
            }.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {
                "brightness": "pctrange:0:101",
                "contrast": "pctrange:0:101",
                "fade": "pctrange:0:101",
                "clipping_boundary_type": "clipb:1,2",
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
    schema.pop("count_boundary_points", None)
    return schema


def wipeout_session(text, dxfattribs, boundary, steps) -> list:
    if text is not None:
        entity = Wipeout.from_text(text)
    else:
        entity = Wipeout.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if boundary is not None:
            entity.boundary_path = [tuple(p) for p in boundary]
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "insert": freeze(entity.dxf.insert),
                            "u_pixel": freeze(entity.dxf.u_pixel),
                            "v_pixel": freeze(entity.dxf.v_pixel),
                            "image_size": freeze(entity.dxf.image_size),
                            "flags": freeze(entity.dxf.flags),
                            "brightness": freeze(entity.dxf.brightness),
                            "n_boundary": len(entity.boundary_path),
                            "boundary": [[float(v) for v in p] for p in entity.boundary_path],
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
                            "u_pixel": freeze(entity.dxf.u_pixel),
                            "v_pixel": freeze(entity.dxf.v_pixel),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


WIPEOUT_CASES = [
    {
        "id": "load-r2000",
        "ty": "wipeout",
        "marker": SUBCLASS_MARKER,
        "text": WIPEOUT_R2000,
        "dxfattribs": None,
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-default-boundary",
        "ty": "wipeout",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {"image_size": [4, 3]},
        "boundary": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "wipeout",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {
            "insert": [1, 2, 0], "u_pixel": [4, 0, 0], "v_pixel": [0, 3, 0],
            "image_size": [4, 3],
        },
        "boundary": [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
]


def wipeout_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "wipeout",
        "dxftype": "WIPEOUT",
        "marker": case["marker"],
        "schema": wipeout_schema(),
        "mapping": {str(k): v for k, v in merged_wipeout_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBWIPEOUT_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "boundary": case["boundary"],
        "steps": case["steps"],
    }


def test_rust_wipeout_matches_python_oracle(tmp_path):
    for case in WIPEOUT_CASES:
        assert_parity(
            [wipeout_payload(case)],
            lambda c: wipeout_session(case["text"], case["dxfattribs"], case["boundary"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
