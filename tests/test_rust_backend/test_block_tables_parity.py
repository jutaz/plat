# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: BLOCK_RECORD/UCS/VPORT table entries evaluated against Rust.

Mirrors `test_tables_parity.py` (one ty per entry, `run_line_case` arms).
Python `BlockRecord`/`UCSTableEntry`/`VPort` are the oracles. Table entries
are DXFEntity objects in the TABLES section: the head is 0/handle/330-owner
with no AcDbEntity block, payload order is `[base, AcDbSymbolTableRecord,
AcDb*TableRecord]`. No transform on any oracle (none defines one);
document-dependent paths (BLOCK_RECORD contents, handles) are out. Scope is
load/export; BLOCK_RECORD R12 export raises DXFInternalEzdxfError on both
sides; VPORT `sun_handle` loads but is not exported (oracle export order).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.blockrecord import (
    BlockRecord,
    acdb_blockrec,
    acdb_blockrec_group_codes,
)
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.layer import acdb_symbol_table_record
from ezdxf.entities.ucs import UCSTableEntry, acdb_ucs, acdb_ucs_group_codes
from ezdxf.entities.vport import VPort, acdb_vport, acdb_vport_group_codes
from ezdxf.lldxf.const import (
    DXF12,
    DXF2007,
    DXFInternalEzdxfError,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

CATCH = (
    ValueError,
    TypeError,
    AttributeError,
    DXFValueError,
    DXFInternalEzdxfError,
)

BLOCKRECORD_R2000 = """0
BLOCK_RECORD
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbBlockTableRecord
2
MyBlock
340
1A
70
0
280
1
281
0
"""

UCS_R2000 = """0
UCS
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbUCSTableRecord
2
Test
70
0
10
1.0
20
2.0
30
3.0
11
1.0
21
0.0
31
0.0
12
0.0
22
1.0
32
0.0
"""

VPORT_R2000 = """0
VPORT
5
0
330
0
100
AcDbSymbolTableRecord
100
AcDbViewportTableRecord
2
*Active
70
0
10
0.0
20
0.0
11
1.0
21
1.0
12
0.0
22
0.0
13
0.0
23
0.0
14
0.5
24
0.5
15
0.5
25
0.5
16
0.0
26
0.0
36
1.0
17
0.0
27
0.0
37
0.0
40
1000.0
41
1.34
42
50.0
43
0.0
44
0.0
50
0.0
51
0.0
71
0
72
1000
73
1
74
3
75
0
76
0
77
0
78
0
281
0
65
0
"""

BLOCKRECORD_NAMES = [
    "handle", "owner", "name", "layout", "explode", "scale", "units",
]
# Oracle export order: name, layout, units, explode, scale.
BLOCKRECORD_ATTRS = ["name", "layout", "units", "explode", "scale"]

UCS_NAMES = ["handle", "owner", "name", "flags", "origin", "xaxis", "yaxis"]
UCS_ATTRS = ["name", "flags", "origin", "xaxis", "yaxis"]

# Oracle export order (sun_handle loads but is never exported).
VPORT_ATTRS = [
    "name", "flags", "lower_left", "upper_right", "center", "snap_base",
    "snap_spacing", "grid_spacing", "direction", "target", "height",
    "aspect_ratio", "focal_length", "front_clipping", "back_clipping",
    "snap_rotation", "view_twist", "view_mode", "circle_sides",
    "fast_zoom", "ucs_icon", "snap_on", "grid_on", "snap_style",
    "snap_isopair", "plot_style_sheet", "render_mode", "ucs_vp",
    "ucs_origin", "ucs_xaxis", "ucs_yaxis", "ucs_handle",
    "base_ucs_handle", "ucs_ortho_type", "elevation", "unknown1",
    "shade_plot_setting", "major_grid_lines", "background_handle",
    "shade_plot_handle", "visual_style_handle", "default_lighting_on",
    "default_lighting_type", "brightness", "contrast",
    "ambient_color_aci", "ambient_true_color", "ambient_color_name",
]
VPORT_NAMES = VPORT_ATTRS + ["sun_handle"]

# Attrs with a DXF default: direct access on both sides. The rest use
# dxf.get(key, None) / opt_attr (missing -> None/null).
VPORT_DEFAULTED = {
    "name", "flags", "lower_left", "upper_right", "center", "snap_base",
    "snap_spacing", "grid_spacing", "direction", "target", "height",
    "aspect_ratio", "focal_length", "front_clipping", "back_clipping",
    "snap_rotation", "view_twist", "view_mode", "circle_sides",
    "fast_zoom", "ucs_icon", "snap_on", "grid_on", "snap_style",
    "snap_isopair", "render_mode", "ucs_vp", "elevation",
}

VPORT_2D = {
    "lower_left", "upper_right", "center", "snap_base",
    "snap_spacing", "grid_spacing",
}

REMAP = {
    "units": "intrange:0:25",
    "render_mode": "intrange:0:7",
    "ucs_ortho_type": "intrange:0:7",
}

FIXERS = {
    "_return_default": "default",
    "fix_lineweight": "lineweight",
    "fix_layer_color": "fix_layer_color",
    "fix_layer_lineweight": "fix_layer_lineweight",
}


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _freeze2d(value):
    """2D points are 2 components: the loader stores 3 on load while fresh
    defaults are Vec2, so both shapes truncate to the exported truth."""
    frozen = _freeze(value)
    if isinstance(frozen, list):
        return frozen[:2]
    return frozen


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_blockrecord_codes = _merge_codes(acdb_blockrec_group_codes)
merged_ucs_codes = _merge_codes(acdb_ucs_group_codes)
merged_vport_codes = _merge_codes(acdb_vport_group_codes)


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
        if validator_name == "_validator":
            validator_name = REMAP.get(name, validator_name)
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


def blockrecord_schema() -> dict:
    return _build_schema([acdb_blockrec], BLOCKRECORD_NAMES)


def ucs_schema() -> dict:
    return _build_schema([acdb_ucs], UCS_NAMES)


def vport_schema() -> dict:
    return _build_schema([acdb_vport], VPORT_NAMES)


def blockrecord_session(text, dxfattribs, steps) -> list:
    entity = (
        BlockRecord.from_text(text)
        if text is not None
        else BlockRecord.new(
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
                            "name": entity.dxf.name,
                            "layout": entity.dxf.layout,
                            "units": entity.dxf.units,
                            "explode": entity.dxf.explode,
                            "scale": entity.dxf.scale,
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


def ucs_session(text, dxfattribs, steps) -> list:
    entity = (
        UCSTableEntry.from_text(text)
        if text is not None
        else UCSTableEntry.new(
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
                            "name": entity.dxf.name,
                            "flags": entity.dxf.flags,
                            "origin": _freeze(entity.dxf.origin),
                            "xaxis": _freeze(entity.dxf.xaxis),
                            "yaxis": _freeze(entity.dxf.yaxis),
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


def vport_session(text, dxfattribs, steps) -> list:
    entity = (
        VPort.from_text(text)
        if text is not None
        else VPort.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in VPORT_NAMES:
                    if name in VPORT_2D:
                        view[name] = _freeze2d(getattr(entity.dxf, name))
                    elif name in VPORT_DEFAULTED:
                        view[name] = _freeze(getattr(entity.dxf, name))
                    else:
                        view[name] = _freeze(entity.dxf.get(name, None))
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


BLOCK_TABLES_CASES = [
    {
        "id": "blockrecord-load-r2000",
        "ty": "blockrecord",
        "dxftype": "BLOCK_RECORD",
        "text": BLOCKRECORD_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "blockrecord-new",
        "ty": "blockrecord",
        "dxftype": "BLOCK_RECORD",
        "text": None,
        "dxfattribs": {"name": "MyBlock", "units": 4},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "blockrecord-export-r12",
        "ty": "blockrecord",
        "dxftype": "BLOCK_RECORD",
        "text": None,
        "dxfattribs": {"name": "MyBlock"},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "ucs-load-r2000",
        "ty": "ucs",
        "dxftype": "UCS",
        "text": UCS_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "ucs-new",
        "ty": "ucs",
        "dxftype": "UCS",
        "text": None,
        "dxfattribs": {"name": "Test", "origin": [1, 2, 3]},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "ucs-export-r12",
        "ty": "ucs",
        "dxftype": "UCS",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "vport-load-r2000",
        "ty": "vport",
        "dxftype": "VPORT",
        "text": VPORT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "vport-new",
        "ty": "vport",
        "dxftype": "VPORT",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "vport-export-r12",
        "ty": "vport",
        "dxftype": "VPORT",
        "text": None,
        "dxfattribs": {"name": "Test"},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def block_tables_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "blockrecord":
        schema, mapping, attrs = (
            blockrecord_schema(),
            merged_blockrecord_codes,
            BLOCKRECORD_ATTRS,
        )
    elif ty == "ucs":
        schema, mapping, attrs = (
            ucs_schema(),
            merged_ucs_codes,
            UCS_ATTRS,
        )
    else:
        schema, mapping, attrs = (
            vport_schema(),
            merged_vport_codes,
            VPORT_ATTRS,
        )
    return {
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
                    "blockrecord": "AcDbBlockTableRecord",
                    "ucs": "AcDbUCSTableRecord",
                    "vport": "AcDbViewportTableRecord",
                }[ty],
                "attrs": attrs,
            },
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def block_tables_session(case: dict) -> list:
    ty = case["ty"]
    if ty == "blockrecord":
        return blockrecord_session(case["text"], case["dxfattribs"], case["steps"])
    if ty == "ucs":
        return ucs_session(case["text"], case["dxfattribs"], case["steps"])
    return vport_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_block_tables_match_python_oracle(tmp_path):
    for case in BLOCK_TABLES_CASES:
        assert_parity(
            [block_tables_payload(case)],
            lambda c: block_tables_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
