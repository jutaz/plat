# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: SUN behavior evaluated against Rust.

Mirrors `test_133_sun.py` (scoped): load/export (AcDbSun
subclass, flat scalars), fresh-entity defaults, R2007 export,
below-gate (R2000) export. Python `Sun` is the oracle. SUN is a
DXFObject (OBJECTS section): the object head is 0/handle/330-owner
with no AcDbEntity block. No transform on the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.sun import Sun, acdb_sun, acdb_sun_group_codes
from ezdxf.lldxf.const import DXF2000, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUN_R2007 = """0
SUN
5
0
330
0
100
AcDbSun
90
1
290
1
63
7
421
16777215
40
1.0
291
1
91
2456922
92
43200
292
0
70
0
71
256
280
1
"""


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_sun_codes = _merge_codes(acdb_sun_group_codes)

SUN_NAMES = [
    "handle", "owner", "version", "status", "color", "true_color",
    "intensity", "shadows", "julian_day", "time",
    "daylight_savings_time", "shadow_type", "shadow_map_size",
    "shadow_softness",
]

ACDBSUN_ATTRS = [
    "version", "status", "color", "true_color", "intensity",
    "shadows", "julian_day", "time", "daylight_savings_time",
    "shadow_type", "shadow_map_size", "shadow_softness",
]


def sun_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_sun)
    schema = {}
    for name in SUN_NAMES:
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
            "default": dxfattrib.default,
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def sun_session(text, dxfattribs, steps) -> list:
    entity = Sun.from_text(text) if text is not None else Sun.new(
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
                            "version": entity.dxf.version,
                            "status": entity.dxf.status,
                            "color": entity.dxf.color,
                            "true_color": entity.dxf.true_color,
                            "intensity": entity.dxf.intensity,
                            "shadows": entity.dxf.shadows,
                            "julian_day": entity.dxf.julian_day,
                            "time": entity.dxf.time,
                            "daylight_savings_time": entity.dxf.daylight_savings_time,
                            "shadow_type": entity.dxf.shadow_type,
                            "shadow_map_size": entity.dxf.shadow_map_size,
                            "shadow_softness": entity.dxf.shadow_softness,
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


SUN_CASES = [
    {
        "id": "load-r2007",
        "ty": "sun",
        "text": SUN_R2007,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-defaults",
        "ty": "sun",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "below-gate",
        "ty": "sun",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "export", "writer_version": DXF2000}],
    },
]


def sun_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "sun",
        "dxftype": "SUN",
        "schema": sun_schema(),
        "mapping": {str(k): v for k, v in merged_sun_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSun", "attrs": ACDBSUN_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_sun_matches_python_oracle(tmp_path):
    for case in SUN_CASES:
        assert_parity(
            [sun_payload(case)],
            lambda c: sun_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
