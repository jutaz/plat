# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: CLASS / ACDBDICTIONARYWDFLT / ACDBPLACEHOLDER / VBA_PROJECT.

- CLASS (no handle/owner, flat 1/2/3/90/91/280/281 export order,
  R2000 gate).
- ACDBDICTIONARYWDFLT (DICTIONARY payload + AcDbDictionaryWithDefault
  marker + 340 default handle; reuses the dictionary entry side
  storage).
- ACDBPLACEHOLDER (head only, R2000 gate).
- VBA_PROJECT (AcDbVbaProject marker + 90 length + 310 byte chunks
  of 127; missing payload subclass is IndexError; R2000 gate).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dictionary import DictionaryWithDefault
from ezdxf.entities.dxfclass import DXFClass, class_def, class_def_group_codes
from ezdxf.entities.dxfentity import DXFAttributes
from ezdxf.entities.dxfobj import Placeholder, VBAProject
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

CLASS_TEXT = """0
CLASS
1
AcDbMLeader
2
AcMLeader
3
MLeader
90
1153
91
0
280
0
281
0
"""

WDFLT_TEXT = """0
ACDBDICTIONARYWDFLT
5
ABBA
330
0
100
AcDbDictionary
280
0
281
1
3
A
350
AA
100
AcDbDictionaryWithDefault
340
BB
"""

PLACEHOLDER_TEXT = """0
ACDBPLACEHOLDER
5
ABBA
330
0
"""

VBA_TEXT = """0
VBA_PROJECT
5
ABBA
330
0
100
AcDbVbaProject
90
3
310
AABBCC
"""

CLASS_ATTRS = [
    "name", "cpp_class_name", "app_name", "flags", "instance_count",
    "was_a_proxy", "is_an_entity",
]


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def class_schema() -> dict:
    defs = DXFAttributes(class_def)
    schema = {}
    for name in CLASS_ATTRS:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None,
            "fixer": None,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def class_session(text, steps) -> list:
    entity = DXFClass.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {"ok": {name: _freeze(entity.dxf.get(name, None)) for name in CLASS_ATTRS}}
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


def wdflt_session(text, steps) -> list:
    entity = DictionaryWithDefault.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                # value_code mirrors the dictionary lane: 350, or 360
                # accepted on load and normalized.
                results.append(
                    {
                        "ok": {
                            "hard_owned": entity.dxf.get("hard_owned", None),
                            "cloning": entity.dxf.get("cloning", None),
                            "entries": [
                                [key, entity.get(key)] for key in entity.keys()
                            ],
                            "value_code": 350,
                            "default": entity.dxf.get("default", None),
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


def placeholder_session(text, steps) -> list:
    entity = Placeholder.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "export":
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


def vba_session(text, steps) -> list:
    try:
        entity = VBAProject.from_text(text)
    except (ValueError, TypeError, AttributeError, IndexError, DXFValueError) as e:
        return [{"error": type(e).__name__} for _ in steps]
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": {"data": entity.data.hex()}})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, IndexError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


STRUCT_CASES = [
    {
        "id": "load-class",
        "ty": "dxfclass",
        "dxftype": "CLASS",
        "text": CLASS_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "class-below-gate",
        "ty": "dxfclass",
        "dxftype": "CLASS",
        "text": CLASS_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-wdflt",
        "ty": "dictwdf",
        "dxftype": "ACDBDICTIONARYWDFLT",
        "text": WDFLT_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "load-placeholder",
        "ty": "placeholder",
        "dxftype": "ACDBPLACEHOLDER",
        "text": PLACEHOLDER_TEXT,
        "steps": [{"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "placeholder-below-gate",
        "ty": "placeholder",
        "dxftype": "ACDBPLACEHOLDER",
        "text": PLACEHOLDER_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-vba",
        "ty": "vbaproject",
        "dxftype": "VBA_PROJECT",
        "text": VBA_TEXT,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "vba-missing-subclass",
        "ty": "vbaproject",
        "dxftype": "VBA_PROJECT",
        "text": "0\nVBA_PROJECT\n5\nABBA\n330\n0\n",
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "vba-below-gate",
        "ty": "vbaproject",
        "dxftype": "VBA_PROJECT",
        "text": VBA_TEXT,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def obj_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "dxfclass":
        schema = class_schema()
        codes = {str(k): v for k, v in class_def_group_codes.items()}
        markers = [{"marker": None, "attrs": CLASS_ATTRS}]
    elif ty == "dictwdf":
        from ezdxf.entities.dictionary import (
            acdb_dictionary,
            acdb_dictionary_group_codes,
        )
        from ezdxf.entities.dxfentity import base_class

        defs = DXFAttributes(base_class, acdb_dictionary)
        schema = {}
        for name in ["handle", "owner", "hard_owned", "cloning"]:
            a = defs.get(name)
            schema[name] = {
                "code": a.code,
                "default": _freeze(a.default),
                "optional": bool(a.optional),
                "xtype": None,
                "validator": None,
                "fixer": None,
                "dxfversion": a.dxfversion,
            }
        codes = {str(k): v for k, v in acdb_dictionary_group_codes.items()}
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbDictionary", "attrs": ["hard_owned", "cloning"]},
            {"marker": "AcDbDictionaryWithDefault", "attrs": []},
        ]
    elif ty == "placeholder":
        schema = {}
        codes = {}
        markers = [{"marker": None, "attrs": []}]
    else:
        schema = {}
        codes = {}
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbVbaProject", "attrs": []},
        ]
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": codes,
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": None,
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    ty = case["ty"]
    if ty == "dxfclass":
        return class_session(case["text"], case["steps"])
    if ty == "dictwdf":
        return wdflt_session(case["text"], case["steps"])
    if ty == "placeholder":
        return placeholder_session(case["text"], case["steps"])
    return vba_session(case["text"], case["steps"])


def test_rust_struct_match_oracle(tmp_path):
    for case in STRUCT_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
