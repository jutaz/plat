# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VIEW table entry + DICTIONARY object evaluated against Rust.

Mirrors the table lanes (ty-dispatched `run_line_case` arms, TABLES head
for VIEW; DXFObject head for DICTIONARY). Python `View`/`Dictionary` are
the oracles. Dictionary entries (3/350 key/handle pairs) are side storage
like the multileader repeat groups; handle resolution needs a document
and is out of scope. No transform on either oracle. Scope is load/export.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dictionary import (
    Dictionary,
    acdb_dictionary,
    acdb_dictionary_group_codes,
)
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.layer import acdb_symbol_table_record
from ezdxf.entities.view import View, acdb_view, acdb_view_group_codes
from ezdxf.lldxf.const import (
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

CATCH = (ValueError, TypeError, AttributeError, DXFValueError)

VIEW_R2000 = """0
VIEW
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbViewTableRecord
2
Test
70
0
40
10.0
41
20.0
10
1.0
20
2.0
11
0.0
21
0.0
31
1.0
12
0.0
22
0.0
32
0.0
42
50.0
43
0.0
44
0.0
50
0.0
71
0
"""

DICT_R2000 = """0
DICTIONARY
5
C
330
0
100
AcDbDictionary
281
1
3
ACAD_COLOR
350
73
3
ACAD_GROUP
350
D
3
ACAD_LAYOUT
350
1A
"""


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_view_codes = _merge_codes(acdb_view_group_codes)
merged_dict_codes = _merge_codes(acdb_dictionary_group_codes)

# Oracle export order for VIEW.
VIEW_ATTRS = [
    "name", "flags", "height", "width", "center", "direction",
    "target", "focal_length", "front_clipping", "back_clipping",
    "view_twist", "view_mode", "render_mode", "ucs", "ucs_origin",
    "ucs_xaxis", "ucs_yaxis", "ucs_ortho_type", "elevation",
    "ucs_handle", "base_ucs_handle", "camera_plottable",
    "background_handle", "live_selection_handle", "visual_style_handle",
    "sun_handle",
]
VIEW_NAMES = VIEW_ATTRS

DICT_NAMES = ["handle", "owner", "hard_owned", "cloning"]
DICT_ATTRS: list = []


def _build_schema(subclasses, names, remap=None) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
        }.get(fixer_kind, fixer_kind)
        if fixer_kind == "<lambda>":
            fixer_kind = {"ucs_ortho_type": "zero"}.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = (remap or {}).get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": _freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def view_schema() -> dict:
    return _build_schema(
        [acdb_symbol_table_record, acdb_view],
        VIEW_NAMES,
        {"render_mode": "intrange:0:7", "ucs_ortho_type": "intrange:0:7"},
    )


def dict_schema() -> dict:
    schema = _build_schema([acdb_dictionary], DICT_NAMES)
    if schema.get("cloning", {}).get("validator") == "_validator":
        schema["cloning"]["validator"] = "intrange:0:6"
    return schema


def view_session(text, dxfattribs, steps) -> list:
    entity = (
        View.from_text(text)
        if text is not None
        else View.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in VIEW_NAMES:
                    try:
                        val = _freeze(getattr(entity.dxf, name))
                    except AttributeError:
                        val = _freeze(entity.dxf.get(name, None))
                    # 2D center truncates to the exported truth (Vec3 on
                    # load, Vec2 fresh) like the VPORT lane.
                    if name == "center" and isinstance(val, list):
                        val = val[:2]
                    view[name] = val
                results.append({"ok": view})
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                entity.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            else:
                raise AssertionError(f"unknown op: {op}")
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


def dict_session(text, dxfattribs, steps) -> list:
    entity = (
        Dictionary.from_text(text)
        if text is not None
        else Dictionary.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "hard_owned": entity.dxf.hard_owned,
                            "cloning": entity.dxf.cloning,
                            "entries": [[k, v] for k, v in entity._data.items()],
                            "value_code": entity._value_code,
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
        except CATCH as e:
            results.append({"error": type(e).__name__})
    return results


VIEW_DICT_CASES = [
    {
        "id": "view-load-r2000",
        "ty": "view",
        "dxftype": "VIEW",
        "text": VIEW_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "view-new",
        "ty": "view",
        "dxftype": "VIEW",
        "text": None,
        "dxfattribs": {"name": "Test", "height": 10.0},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "dict-load-r2000",
        "ty": "dictionary",
        "dxftype": "DICTIONARY",
        "text": DICT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "dict-new",
        "ty": "dictionary",
        "dxftype": "DICTIONARY",
        "text": None,
        "dxfattribs": {"hard_owned": 1},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
]


def view_dict_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "view":
        schema, mapping, attrs, marker = (
            view_schema(), merged_view_codes, VIEW_ATTRS, "AcDbViewTableRecord",
        )
        subclasses = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSymbolTableRecord", "attrs": []},
            {"marker": marker, "attrs": attrs},
        ]
    else:
        schema, mapping, attrs, marker = (
            dict_schema(), merged_dict_codes, DICT_ATTRS, "AcDbDictionary",
        )
        subclasses = [
            {"marker": None, "attrs": []},
            {"marker": marker, "attrs": ["hard_owned", "cloning"]},
        ]
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "marker": marker,
        "schema": schema,
        "mapping": {str(k): v for k, v in mapping.items()},
        "subclasses": subclasses,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def view_dict_session(case: dict) -> list:
    if case["ty"] == "view":
        return view_session(case["text"], case["dxfattribs"], case["steps"])
    return dict_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_view_dictionary_match_python_oracle(tmp_path):
    for case in VIEW_DICT_CASES:
        assert_parity(
            [view_dict_payload(case)],
            lambda c: view_dict_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
