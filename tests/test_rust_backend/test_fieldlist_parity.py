# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: FIELDLIST / LAYER_FILTER behavior evaluated against Rust.

Scoped to the two IDBuffer subclasses: FIELDLIST (AcDbIdSet flags
scalar + AcDbFieldList marker; oracle loads handles from subclass 1
which carries no 330s, so handles are always empty and export writes
no handles) and LAYER_FILTER (AcDbFilter + AcDbLayerFilter markers,
handles loaded from subclass 2 and re-emitted). Both R2000-gated.
Python `FieldList`/`LayerFilter` are the oracles.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.idbuffer import (
    FieldList,
    LayerFilter,
    acdb_field_list,
    acdb_filter,
    acdb_id_set,
    acdb_id_set_group_codes,
    acdb_layer_filter,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

FIELDLIST_TEXT = """0
FIELDLIST
5
ABBA
330
0
100
AcDbIdSet
90
0
100
AcDbFieldList
330
AA
330
BB
"""

LAYER_FILTER_TEXT = """0
LAYER_FILTER
5
ABBA
330
0
100
AcDbFilter
100
AcDbLayerFilter
330
AA
330
BB
"""


def fieldlist_session(text, steps) -> list:
    entity = FieldList.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "flags": entity.dxf.get("flags", None),
                            "handles": list(entity.handles),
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


def layerfilter_session(text, steps) -> list:
    entity = LayerFilter.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": {"handles": list(entity.handles)}})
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


FILTER_CASES = [
    {
        "id": "load-fieldlist",
        "ty": "fieldlist",
        "dxftype": "FIELDLIST",
        "text": FIELDLIST_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "fieldlist-below-gate",
        "ty": "fieldlist",
        "dxftype": "FIELDLIST",
        "text": FIELDLIST_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-layerfilter",
        "ty": "layerfilter",
        "dxftype": "LAYER_FILTER",
        "text": LAYER_FILTER_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "layerfilter-below-gate",
        "ty": "layerfilter",
        "dxftype": "LAYER_FILTER",
        "text": LAYER_FILTER_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]

FIELDSET_DEFS = DXFAttributes(base_class, acdb_id_set)


def obj_payload(case: dict) -> dict:
    if case["ty"] == "fieldlist":
        defs = FIELDSET_DEFS
        attrs = ["flags"]
        codes = acdb_id_set_group_codes
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbIdSet", "attrs": ["flags"]},
            {"marker": "AcDbFieldList", "attrs": []},
        ]
    else:
        defs = DXFAttributes(base_class, acdb_filter, acdb_layer_filter)
        attrs = []
        codes = {}
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbFilter", "attrs": []},
            {"marker": "AcDbLayerFilter", "attrs": []},
        ]
    schema = {}
    for name in ["handle", "owner"] + attrs:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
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
    merged = {}
    for code, name in codes.items():
        merged.setdefault(code, name)
    return {
        "id": case["id"],
        "ty": case["ty"],
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": {str(k): v for k, v in merged.items()},
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": None,
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "fieldlist":
        return fieldlist_session(case["text"], case["steps"])
    return layerfilter_session(case["text"], case["steps"])


def test_rust_fieldlist_layerfilter_match_oracle(tmp_path):
    for case in FILTER_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
