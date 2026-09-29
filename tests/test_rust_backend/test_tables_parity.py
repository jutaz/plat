# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: symbol-table entries evaluated against Rust.

Mirrors `test_117_layer_table_entry.py`, `test_121_ltype_table_entry.py`
and `test_120_style_table_entry.py` (scoped): load/export (flat scalars
through `run_line_case`; LTYPE pattern string side data), fresh-entity
defaults, R12 export. Python `Layer`/`Linetype`/`Textstyle` are the
oracles. Table entries are DXFEntity objects in the TABLES section: the
head is 0/handle/330-owner with no AcDbEntity block, payload order is
`[base, AcDbSymbolTableRecord, AcDb*TableRecord]`. No transform on any
oracle; document-dependent paths (handles, complex linetypes) are out.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.layer import (
    Layer,
    acdb_layer_table_record,
    acdb_layer_table_record_group_codes,
    acdb_symbol_table_record,
)
from ezdxf.entities.ltype import Linetype, acdb_linetype, acdb_linetype_group_codes
from ezdxf.entities.textstyle import Textstyle, acdb_style, acdb_style_group_codes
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

LAYER_R2000 = """0
LAYER
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbLayerTableRecord
2
Walls
70
0
62
7
6
Continuous
290
1
370
25
390
1A
347
2B
"""

LTYPE_R2000 = """0
LTYPE
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbLinetypeTableRecord
2
DASHED
3
Dashed line
70
0
72
65
73
2
40
0.75
49
0.5
74
0
49
-0.25
74
0
"""

STYLE_R2000 = """0
STYLE
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbTextStyleTableRecord
2
Test
70
0
40
0.0
41
1.0
50
0.0
71
0
42
2.5
3
arial.ttf
4

"""


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_layer_codes = _merge_codes(acdb_layer_table_record_group_codes)
merged_ltype_codes = _merge_codes(acdb_linetype_group_codes)
merged_style_codes = _merge_codes(acdb_style_group_codes)

LAYER_NAMES = [
    "handle", "owner", "name", "flags", "color", "true_color",
    "linetype", "plot", "lineweight", "plotstyle_handle",
    "material_handle", "unknown1",
]
LAYER_ATTRS = [
    "name", "flags", "color", "true_color", "linetype", "plot",
    "lineweight", "plotstyle_handle", "material_handle", "unknown1",
]

LTYPE_NAMES = ["handle", "owner", "name", "description", "flags"]
LTYPE_ATTRS = ["name", "flags", "description"]

STYLE_NAMES = [
    "handle", "owner", "name", "flags", "height", "width",
    "oblique", "generation_flags", "last_height", "font", "bigfont",
]
STYLE_ATTRS = [
    "name", "flags", "height", "width", "oblique",
    "generation_flags", "last_height", "font", "bigfont",
]

FIXERS = {
    "_return_default": "default",
    "fix_lineweight": "lineweight",
    "fix_layer_color": "fix_layer_color",
    "fix_layer_lineweight": "fix_layer_lineweight",
}


def _build_schema(subclasses, names) -> dict:
    defs = DXFAttributes(base_class, acdb_symbol_table_record, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = FIXERS.get(fixer_kind, fixer_kind)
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


def layer_schema() -> dict:
    return _build_schema([acdb_layer_table_record], LAYER_NAMES)


def ltype_schema() -> dict:
    return _build_schema([acdb_linetype], LTYPE_NAMES)


def style_schema() -> dict:
    return _build_schema([acdb_style], STYLE_NAMES)


def _pattern_view(entity) -> dict:
    tags = entity.pattern_tags.tags
    length = None
    for tag in tags:
        if tag.code == 40:
            length = tag.value
            break
    return {
        "length": length,
        "elements": [tag.value for tag in tags if tag.code == 49],
        "complex": entity.pattern_tags.is_complex_type(),
    }


def layer_session(text, dxfattribs, steps) -> list:
    entity = Layer.from_text(text) if text is not None else Layer.new(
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
                            "name": entity.dxf.name,
                            "flags": entity.dxf.flags,
                            "color": entity.dxf.color,
                            "true_color": entity.dxf.get("true_color", None),
                            "linetype": entity.dxf.linetype,
                            "plot": entity.dxf.plot,
                            "lineweight": entity.dxf.lineweight,
                            "plotstyle_handle": entity.dxf.get("plotstyle_handle", None),
                            "material_handle": entity.dxf.get("material_handle", None),
                            "unknown1": entity.dxf.get("unknown1", None),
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


def ltype_session(text, dxfattribs, pattern, steps) -> list:
    if text is not None:
        entity = Linetype.from_text(text)
    else:
        entity = Linetype.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
        if pattern is not None:
            entity.setup_pattern([pattern["length"]] + pattern["elements"])
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "name": entity.dxf.get("name", None),
                            "description": entity.dxf.description,
                            "flags": entity.dxf.flags,
                        }
                    }
                )
            elif op == "pattern":
                results.append({"ok": _pattern_view(entity)})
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


def style_session(text, dxfattribs, steps) -> list:
    entity = Textstyle.from_text(text) if text is not None else Textstyle.new(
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
                            "name": entity.dxf.name,
                            "flags": entity.dxf.flags,
                            "height": entity.dxf.height,
                            "width": entity.dxf.width,
                            "oblique": entity.dxf.oblique,
                            "generation_flags": entity.dxf.generation_flags,
                            "last_height": entity.dxf.last_height,
                            "font": entity.dxf.font,
                            "bigfont": entity.dxf.bigfont,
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


TABLES_CASES = [
    {
        "id": "layer-load-r2000",
        "ty": "layer",
        "dxftype": "LAYER",
        "text": LAYER_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "layer-new",
        "ty": "layer",
        "dxftype": "LAYER",
        "text": None,
        "dxfattribs": {"name": "Walls", "color": 3},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "layer-export-r12",
        "ty": "layer",
        "dxftype": "LAYER",
        "text": None,
        "dxfattribs": {"name": "Walls"},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "ltype-load-r2000",
        "ty": "ltype",
        "dxftype": "LTYPE",
        "text": LTYPE_R2000,
        "dxfattribs": None,
        "pattern": None,
        "steps": [
            {"op": "attrs"},
            {"op": "pattern"},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "ltype-new-pattern",
        "ty": "ltype",
        "dxftype": "LTYPE",
        "text": None,
        "dxfattribs": {"name": "DASHED", "description": "Dashed"},
        "pattern": {"length": 0.75, "elements": [0.5, -0.25]},
        "steps": [
            {"op": "attrs"},
            {"op": "pattern"},
            {"op": "export", "writer_version": DXF2000},
        ],
    },
    {
        "id": "ltype-new-empty",
        "ty": "ltype",
        "dxftype": "LTYPE",
        "text": None,
        "dxfattribs": {"name": "EMPTY"},
        "pattern": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "ltype-export-r12",
        "ty": "ltype",
        "dxftype": "LTYPE",
        "text": None,
        "dxfattribs": {"name": "DASHED"},
        "pattern": {"length": 0.75, "elements": [0.5, -0.25]},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "textstyle-load-r2000",
        "ty": "textstyle",
        "dxftype": "STYLE",
        "text": STYLE_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "textstyle-new",
        "ty": "textstyle",
        "dxftype": "STYLE",
        "text": None,
        "dxfattribs": {"name": "Test", "font": "arial.ttf"},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "textstyle-export-r12",
        "ty": "textstyle",
        "dxftype": "STYLE",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def tables_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "layer":
        schema, mapping, attrs = (
            layer_schema(),
            merged_layer_codes,
            LAYER_ATTRS,
        )
    elif ty == "ltype":
        schema, mapping, attrs = (
            ltype_schema(),
            merged_ltype_codes,
            LTYPE_ATTRS,
        )
    else:
        schema, mapping, attrs = (
            style_schema(),
            merged_style_codes,
            STYLE_ATTRS,
        )
    payload = {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": {str(k): v for k, v in mapping.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbSymbolTableRecord", "attrs": []},
            {
                "marker": {
                    "layer": "AcDbLayerTableRecord",
                    "ltype": "AcDbLinetypeTableRecord",
                    "textstyle": "AcDbTextStyleTableRecord",
                }[ty],
                "attrs": attrs,
            },
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }
    if ty == "ltype":
        payload["pattern"] = case.get("pattern")
    if ty == "layer":
        payload["default_attribs"] = dict(Layer.DEFAULT_ATTRIBS)
    return payload


def tables_session(case: dict) -> list:
    ty = case["ty"]
    if ty == "layer":
        return layer_session(case["text"], case["dxfattribs"], case["steps"])
    if ty == "ltype":
        return ltype_session(
            case["text"], case["dxfattribs"], case.get("pattern"), case["steps"]
        )
    return style_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_tables_match_python_oracle(tmp_path):
    for case in TABLES_CASES:
        assert_parity(
            [tables_payload(case)],
            lambda c: tables_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
