# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: FIELD / RASTERVARIABLES behavior evaluated against Rust.

Scoped: FIELD is unregistered so the factory resolves to generic
DXFTagStorage — subclasses ride through as opaque verbatim triples.
RASTERVARIABLES (class_version/frame/quality/units flat scalars with
defaults forced at export, R2000 gate). Python `DXFTagStorage` and
`RasterVariables` are the oracles.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, DXFTagStorage, base_class
from ezdxf.entities.image import (
    RasterVariables,
    acdb_raster_variables,
    acdb_raster_variables_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.extendedtags import ExtendedTags
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

FIELD_TEXT = """0
FIELD
5
ABBA
330
0
100
AcDbField
1
AcObj
2
%<Test>% 
90
0
"""

RASTER_TEXT = """0
RASTERVARIABLES
5
ABBA
330
0
100
AcDbRasterVariables
90
0
70
1
71
1
72
3
"""


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def obj_schema(defs, names) -> dict:
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = {"units": "intrange:0:9"}.get(name, validator_name)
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


def field_session(text, steps) -> list:
    entity = DXFTagStorage.load(ExtendedTags.from_text(text))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                raw = [freeze_tags(s) for s in entity.xtags.subclasses[1:]]
                results.append({"ok": {"raw": raw}})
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


def raster_session(text, dxfattribs, steps) -> list:
    entity = (
        RasterVariables.from_text(text)
        if text is not None
        else RasterVariables.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "class_version": entity.dxf.get("class_version", None),
                            "frame": entity.dxf.get("frame", None),
                            "quality": entity.dxf.get("quality", None),
                            "units": entity.dxf.get("units", None),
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


FIELD_CASES = [
    {
        "id": "load-field",
        "ty": "field",
        "dxftype": "FIELD",
        "text": FIELD_TEXT,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "export", "writer_version": DXF12},
        ],
    },
    {
        "id": "load-raster",
        "ty": "rastervars",
        "dxftype": "RASTERVARIABLES",
        "text": RASTER_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "raster-new",
        "ty": "rastervars",
        "dxftype": "RASTERVARIABLES",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "raster-below-gate",
        "ty": "rastervars",
        "dxftype": "RASTERVARIABLES",
        "text": RASTER_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]

RASTER_DEFS = DXFAttributes(base_class, acdb_raster_variables)


def obj_payload(case: dict) -> dict:
    if case["ty"] == "field":
        attrs = []
        schema = {}
        mapping = {}
        subclasses = [{"marker": None, "attrs": []}]
        marker = "AcDbField"
    else:
        attrs = ["class_version", "frame", "quality", "units"]
        schema = obj_schema(RASTER_DEFS, ["handle", "owner"] + attrs)
        mapping = {
            str(k): v
            for k, v in _merge_codes(acdb_raster_variables_group_codes).items()
        }
        subclasses = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbRasterVariables", "attrs": attrs},
        ]
        marker = "AcDbRasterVariables"
    return {
        "id": case["id"],
        "ty": case["ty"],
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": mapping,
        "subclasses": subclasses,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "field":
        return field_session(case["text"], case["steps"])
    return raster_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_field_rastervars_match_oracle(tmp_path):
    for case in FIELD_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
