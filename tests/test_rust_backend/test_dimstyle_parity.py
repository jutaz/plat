# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: DIMSTYLE table entry evaluated against Rust.

Mirrors `test_block_tables_parity.py` (ty-dispatched `run_line_case`
arm). Python `DimStyle` is the oracle. Handle-level parity only:
post_load_hook/set_handles need a document and are out of scope, so
handle attrs ride as opaque strings. No transform on the oracle.
Scope is load/export across the R12/R2000/R2007 export maps.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dimstyle import (
    DimStyle,
    EXPORT_MAP_R12,
    EXPORT_MAP_R2000,
    EXPORT_MAP_R2007,
    acdb_dimstyle,
    acdb_dimstyle_group_codes,
)
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.layer import acdb_symbol_table_record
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

CATCH = (ValueError, TypeError, AttributeError, DXFValueError)

DIMSTYLE_R2007 = """0
DIMSTYLE
105
0
330
0
100
AcDbSymbolTableRecord
100
AcDbDimStyleTableRecord
2
Standard
70
0
3
<>
4

40
1.0
41
2.5
42
0.625
43
0.38
44
1.25
45
0.0
46
0.0
47
0.0
48
0.0
140
2.5
141
2.5
142
0.0
143
1.0
144
1.0
145
0.0
146
1.0
147
0.09
71
0
72
0
73
1
74
1
75
1
76
1
77
1
78
8
170
0
171
2
172
0
173
0
174
0
175
0
176
0
177
0
178
0
270
2
271
2
272
2
273
2
274
2
40
1.0
340
0
341
0
342
0
343
0
344
0
371
25
372
25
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


merged_dimstyle_codes = _merge_codes(acdb_dimstyle_group_codes)

DIMSTYLE_ATTRS_R2007 = list(EXPORT_MAP_R2007)
DIMSTYLE_ATTRS_R2000 = list(EXPORT_MAP_R2000)
DIMSTYLE_ATTRS_R12 = list(EXPORT_MAP_R12)

DIMSTYLE_NAMES = ["handle", "owner"] + list(
    dict.fromkeys(DIMSTYLE_ATTRS_R2007 + DIMSTYLE_ATTRS_R2000 + DIMSTYLE_ATTRS_R12)
)


def dimstyle_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_symbol_table_record, acdb_dimstyle)
    schema = {}
    for name in DIMSTYLE_NAMES:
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
            validator_name = {"dimaunit": "intrange:0:4"}.get(name, validator_name)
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


def _view(entity) -> dict:
    view = {}
    for name in DIMSTYLE_NAMES:
        if name in ("handle", "owner"):
            continue
        try:
            view[name] = _freeze(getattr(entity.dxf, name))
        except AttributeError:
            view[name] = _freeze(entity.dxf.get(name, None))
    return view


def dimstyle_session(text, dxfattribs, steps) -> list:
    import ezdxf

    # Export needs a document (set_handles); bind one like a loaded doc.
    # post_load_hook never runs here, so this stays handle-level parity.
    doc = ezdxf.new("R2007")
    if text is not None:
        entity = DimStyle.from_text(text)
        entity.doc = doc
    else:
        entity = DimStyle.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}), doc=doc
        )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": _view(entity)})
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


DIMSTYLE_CASES = [
    {
        "id": "dimstyle-load-r2007",
        "ty": "dimstyle",
        "dxftype": "DIMSTYLE",
        "text": DIMSTYLE_R2007,
        "dxfattribs": None,
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "dimstyle-new",
        "ty": "dimstyle",
        "dxftype": "DIMSTYLE",
        "text": None,
        "dxfattribs": {"name": "Test", "dimscale": 2.0},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "export", "writer_version": DXF12},
        ],
    },
]


def dimstyle_payload(case: dict) -> dict:
    # Code 5 is not dimblk for DIMSTYLE: the oracle loader only takes
    # the handle from 105 and ignores code 5, so drop it from the map.
    mapping = {str(k): v for k, v in merged_dimstyle_codes.items() if int(k) != 5}
    return {
        "id": case["id"],
        "ty": "dimstyle",
        "dxftype": case["dxftype"],
        "schema": dimstyle_schema(),
        "mapping": mapping,
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSymbolTableRecord", "attrs": []},
            {"marker": "AcDbDimStyleTableRecord", "attrs": DIMSTYLE_ATTRS_R2007},
        ],
        "export_maps": {
            "AC1009": DIMSTYLE_ATTRS_R12,
            "AC1015": DIMSTYLE_ATTRS_R2000,
            "AC1021": DIMSTYLE_ATTRS_R2007,
        },
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_dimstyle_matches_python_oracle(tmp_path):
    for case in DIMSTYLE_CASES:
        assert_parity(
            [dimstyle_payload(case)],
            lambda c: dimstyle_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
