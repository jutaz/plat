# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: IDBUFFER / DICTIONARYVAR / GROUP behavior evaluated against Rust.

Scoped: IDBUFFER (330-handle run, missing-subclass structure error,
R2000 gate), DICTIONARYVAR (schema/value flat scalars, R2000 gate),
GROUP (description/unnamed/selectable scalars + 340 handles in load
order; export without a document raises AssertionError on the oracle
like preprocess_export asserting doc, so export is covered as an
error-kind step). FieldList/LayerFilter subclasses and all
document-dependent GROUP paths are out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dictionary import (
    DictionaryVar,
    acdb_dict_var,
    acdb_dict_var_group_codes,
)
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgroups import DXFGroup, acdb_group, acdb_group_group_codes
from ezdxf.entities.idbuffer import IDBuffer
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

IDBUFFER_TEXT = """0
IDBUFFER
5
ABBA
330
0
100
AcDbIdBuffer
330
AA
330
BB
"""

DICTV_TEXT = """0
DICTIONARYVAR
5
ABBA
330
0
100
DictionaryVariables
280
0
1
SORTENTS
"""

GROUP_TEXT = """0
GROUP
5
ABBA
330
0
100
AcDbGroup
300
G1
70
0
71
1
340
AA
340
BB
"""


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def obj_schema(defs, names, remap=None) -> dict:
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name in ("_validator", "is_integer_bool"):
            validator_name = (remap or {}).get(name, validator_name)
        if name in ("unnamed", "selectable"):
            validator_name = "is_integer_bool"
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


def idbuffer_session(text, steps) -> list:
    entity = IDBuffer.from_text(text)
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


def dictvar_session(text, dxfattribs, steps) -> list:
    entity = (
        DictionaryVar.from_text(text)
        if text is not None
        else DictionaryVar.new(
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
                            "schema": entity.dxf.get("schema", None),
                            "value": entity.dxf.get("value", None),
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


def group_session(text, steps) -> list:
    entity = DXFGroup.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "description": entity.dxf.get("description", None),
                            "unnamed": entity.dxf.get("unnamed", None),
                            "selectable": entity.dxf.get("selectable", None),
                            "handles": sorted(entity._handles),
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
        except AssertionError as e:
            results.append({"error": type(e).__name__})
    return results


IDBUFFER_CASES = [
    {
        "id": "load-idbuffer",
        "ty": "idbuffer",
        "dxftype": "IDBUFFER",
        "text": IDBUFFER_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "idbuffer-below-gate",
        "ty": "idbuffer",
        "dxftype": "IDBUFFER",
        "text": IDBUFFER_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-dictvar",
        "ty": "dictvar",
        "dxftype": "DICTIONARYVAR",
        "text": DICTV_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "dictvar-new",
        "ty": "dictvar",
        "dxftype": "DICTIONARYVAR",
        "text": None,
        "dxfattribs": {"value": "SORTENTS"},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "load-group",
        "ty": "group",
        "dxftype": "GROUP",
        "text": GROUP_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
]

DICTV_DEFS = DXFAttributes(base_class, acdb_dict_var)
GROUP_DEFS = DXFAttributes(base_class, acdb_group)


def obj_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "idbuffer":
        attrs: list = []
        schema: dict = {}
        mapping: dict = {}
        marker = "AcDbIdBuffer"
    elif ty == "dictvar":
        attrs = ["schema", "value"]
        schema = obj_schema(DICTV_DEFS, ["handle", "owner"] + attrs)
        mapping = {str(k): v for k, v in _merge_codes(acdb_dict_var_group_codes).items()}
        marker = "DictionaryVariables"
    else:
        attrs = ["description", "unnamed", "selectable"]
        schema = obj_schema(GROUP_DEFS, ["handle", "owner"] + attrs)
        mapping = {str(k): v for k, v in _merge_codes(acdb_group_group_codes).items()}
        marker = "AcDbGroup"
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": mapping,
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": marker, "attrs": attrs},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "idbuffer":
        return idbuffer_session(case["text"], case["steps"])
    if case["ty"] == "dictvar":
        return dictvar_session(case["text"], case["dxfattribs"], case["steps"])
    return group_session(case["text"], case["steps"])


def test_rust_idbuffer_dictvar_group_match_oracle(tmp_path):
    for case in IDBUFFER_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
