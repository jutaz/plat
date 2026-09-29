# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: XRECORD / SORTENTSTABLE behavior evaluated against Rust.

Scoped to the two dxfobj.py small objects: XRECORD (cloning scalar +
raw tag run re-emitted verbatim after the AcDbXrecord marker,
R2000 export gate, missing-subclass structure error) and
SORTENTSTABLE (block_record_handle 330 + 331/5 redraw pairs in load
order, R2000 gate). Python `XRecord`/`SortEntsTable` are the oracles.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfobj import (
    SortEntsTable,
    XRecord,
    acdb_sort_ents_table,
    acdb_sort_ents_table_group_codes,
    acdb_xrecord,
)
from ezdxf.lldxf.attributes import group_code_mapping

acdb_xrecord_group_codes = group_code_mapping(acdb_xrecord)
from ezdxf.lldxf.const import (
    DXF12,
    DXF2000,
    DXF2007,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

XRECORD_TEXT = """0
XRECORD
5
ABBA
330
0
100
AcDbXrecord
280
1
1
hello
10
1.0
20
2.0
70
5
"""

XRECORD_NO_CLONE = """0
XRECORD
5
ABBA
330
0
100
AcDbXrecord
1
hello
"""

SORTENTS_TEXT = """0
SORTENTSTABLE
5
ABBA
330
0
100
AcDbSortentsTable
330
FF
331
AA
5
BB
331
CC
5
DD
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
            validator_name = {"cloning": "intrange:0:6"}.get(name, validator_name)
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


def xrecord_session(text, dxfattribs, steps) -> list:
    entity = (
        XRecord.from_text(text)
        if text is not None
        else XRecord.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "cloning": entity.dxf.get("cloning", None),
                            "raw": freeze_tags(entity.tags),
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


def sortents_session(text, dxfattribs, steps) -> list:
    entity = (
        SortEntsTable.from_text(text)
        if text is not None
        else SortEntsTable.new(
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
                            "block_record_handle": entity.dxf.get(
                                "block_record_handle", None
                            ),
                            "table": [[k, v] for k, v in entity.table.items()],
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


XRECORD_CASES = [
    {
        "id": "load-xrecord",
        "ty": "xrecord",
        "dxftype": "XRECORD",
        "text": XRECORD_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "load-no-clone",
        "ty": "xrecord",
        "dxftype": "XRECORD",
        "text": XRECORD_NO_CLONE,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-defaults",
        "ty": "xrecord",
        "dxftype": "XRECORD",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "below-gate",
        "ty": "xrecord",
        "dxftype": "XRECORD",
        "text": XRECORD_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-sortents",
        "ty": "sortents",
        "dxftype": "SORTENTSTABLE",
        "text": SORTENTS_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "sortents-below-gate",
        "ty": "sortents",
        "dxftype": "SORTENTSTABLE",
        "text": SORTENTS_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF2000}],
    },
]

XRECORD_DEFS = DXFAttributes(base_class, acdb_xrecord)
SORTENTS_DEFS = DXFAttributes(base_class, acdb_sort_ents_table)


def obj_payload(case: dict) -> dict:
    if case["ty"] == "xrecord":
        attrs = ["cloning"]
        defs, codes = XRECORD_DEFS, acdb_xrecord_group_codes
        marker = "AcDbXrecord"
    else:
        attrs = ["block_record_handle"]
        defs, codes = SORTENTS_DEFS, acdb_sort_ents_table_group_codes
        marker = "AcDbSortentsTable"
    return {
        "id": case["id"],
        "ty": case["ty"],
        "dxftype": case["dxftype"],
        "schema": obj_schema(defs, ["handle", "owner"] + attrs),
        "mapping": {str(k): v for k, v in _merge_codes(codes).items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": marker, "attrs": attrs},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    if case["ty"] == "xrecord":
        return xrecord_session(case["text"], case["dxfattribs"], case["steps"])
    return sortents_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_xrecord_sortents_match_python_oracle(tmp_path):
    for case in XRECORD_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
