# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LIGHT behavior evaluated against Rust.

Mirrors `test_234_light.py` (scoped): load/export (AcDbLight
subclass), type/status/intensity/location/target/attenuation angles,
transform (WCS location/target). Python `Light` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.light import Light, acdb_light, acdb_light_group_codes
from ezdxf.lldxf.const import DXF2007, DXFValueError, LATEST_DXF_VERSION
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


merged_light_codes = _merge_codes(acdb_entity_group_codes, acdb_light_group_codes)

LIGHT_R2007 = """0
LIGHT
5
0
330
0
100
AcDbEntity
8
0
100
AcDbLight
90
0
1
KeyLight
70
3
290
1
40
1.5
10
1.0
20
2.0
30
3.0
11
4.0
21
5.0
31
6.0
50
30.0
51
45.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


LIGHT_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "version", "name", "type",
    "status", "plot_glyph", "intensity", "location", "target",
    "attenuation_type", "use_attenuation_limits", "attenuation_start_limits",
    "attenuation_end_limits", "hotspot_angle", "falloff_angle",
    "cast_shadows", "shadow_type", "shadow_map_size", "shadow_map_softness",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBLIGHT_ATTRS = [
    "version", "name", "type", "status", "plot_glyph", "intensity",
    "location", "target", "attenuation_type", "use_attenuation_limits",
    "attenuation_start_limits", "attenuation_end_limits", "hotspot_angle",
    "falloff_angle", "cast_shadows", "shadow_type", "shadow_map_size",
    "shadow_map_softness",
]


def light_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_light)
    schema = {}
    for name in LIGHT_NAMES:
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
        if validator_name == "_validator":
            validator_name = {
                "type": "lighttype:1:4",
                "attenuation_type": "valign:0:4",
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


def light_session(text, dxfattribs, steps) -> list:
    entity = Light.from_text(text) if text is not None else Light.new(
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
                            "type": freeze(entity.dxf.type),
                            "intensity": freeze(entity.dxf.intensity),
                            "location": freeze(entity.dxf.location),
                            "target": freeze(entity.dxf.target),
                            "hotspot_angle": freeze(entity.dxf.get("hotspot_angle", None)),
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
                            "location": freeze(entity.dxf.location),
                            "target": freeze(entity.dxf.target),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


LIGHT_CASES = [
    {
        "id": "load-r2007",
        "ty": "light",
        "text": LIGHT_R2007,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-spot",
        "ty": "light",
        "text": None,
        "dxfattribs": {"name": "Spot1", "type": 3, "location": [1, 2, 3], "target": [4, 5, 6]},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "transform-translate",
        "ty": "light",
        "text": None,
        "dxfattribs": {"location": [1, 0, 0], "target": [0, 1, 0]},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
]


def light_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "light",
        "dxftype": "LIGHT",
        "schema": light_schema(),
        "mapping": {str(k): v for k, v in merged_light_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbLight", "attrs": ACDBLIGHT_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_light_matches_python_oracle(tmp_path):
    for case in LIGHT_CASES:
        assert_parity(
            [light_payload(case)],
            lambda c: light_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
