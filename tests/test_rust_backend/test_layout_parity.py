# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: LAYOUT object behavior evaluated against Rust.

Scoped to the DXFLayout object: load/export (AcDbPlotSettings +
AcDbLayout subclasses, flat scalars), fresh-entity defaults, R2000
export, below-gate (R12) export. Python `DXFLayout` is the oracle.
LAYOUT is a DXFObject (OBJECTS section): the object head is
0/handle/330-owner with no AcDbEntity block. No transform on the
oracle. Closure validators are remapped to `intrange:*` keys;
the shade_plot_custom_dpi fixer needs a `fitint:100:32768` key.
`shade_plot_handle` loads but is never exported (it is not in the
oracle export order). The oracle `export_entity` forces the 1024
model-type bit of `plot_layout_flags` for a "Model" name, so all
fixtures use non-MODEL names; document paths (register/map_resources,
paperspace content) are out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.layout import (
    DXFLayout,
    acdb_layout,
    acdb_layout_group_codes,
    acdb_plot_settings,
    acdb_plot_settings_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

DXF2000 = "AC1015"

LAYOUT_R2000 = """0
LAYOUT
5
0
330
0
100
AcDbPlotSettings
1

2

4
A3
6

40
7.5
41
20.0
42
7.5
43
20.0
44
420.0
45
297.0
46
0.0
47
0.0
48
0.0
49
0.0
140
0.0
141
0.0
142
1.0
143
1.0
70
0
72
1
73
0
74
5
7

75
16
76
0
77
2
78
300
147
1.0
148
0.0
149
0.0
100
AcDbLayout
1
Layout1
70
1
71
1
10
0.0
20
0.0
11
420.0
21
297.0
12
0.0
22
0.0
32
0.0
14
1e+20
24
1e+20
34
1e+20
15
-1e+20
25
-1e+20
35
-1e+20
146
0.0
13
0.0
23
0.0
33
0.0
16
1.0
26
0.0
36
0.0
17
0.0
27
1.0
37
0.0
76
1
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


def _freeze2d(value):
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


merged_layout_codes = _merge_codes(
    acdb_plot_settings_group_codes, acdb_layout_group_codes
)

# Full DXFLayout namespace in oracle export order (shade_plot_handle
# loads but is never exported). limmin/limmax are 2D points.
LAYOUT_ATTRS = [
    "page_setup_name", "plot_configuration_file", "paper_size",
    "plot_view_name", "left_margin", "bottom_margin", "right_margin",
    "top_margin", "paper_width", "paper_height", "plot_origin_x_offset",
    "plot_origin_y_offset", "plot_window_x1", "plot_window_y1",
    "plot_window_x2", "plot_window_y2", "scale_numerator",
    "scale_denominator", "plot_layout_flags", "plot_paper_units",
    "plot_rotation", "plot_type", "current_style_sheet",
    "standard_scale_type", "shade_plot_mode",
    "shade_plot_resolution_level", "shade_plot_custom_dpi", "unit_factor",
    "paper_image_origin_x", "paper_image_origin_y",
    "name", "layout_flags", "taborder", "limmin", "limmax",
    "insert_base", "extmin", "extmax", "elevation", "ucs_origin",
    "ucs_xaxis", "ucs_yaxis", "ucs_type",
]

LAYOUT_NAMES = ["handle", "owner"] + LAYOUT_ATTRS + ["shade_plot_handle"]

PLOT_ATTRS = [
    "page_setup_name", "plot_configuration_file", "paper_size",
    "plot_view_name", "left_margin", "bottom_margin", "right_margin",
    "top_margin", "paper_width", "paper_height", "plot_origin_x_offset",
    "plot_origin_y_offset", "plot_window_x1", "plot_window_y1",
    "plot_window_x2", "plot_window_y2", "scale_numerator",
    "scale_denominator", "plot_layout_flags", "plot_paper_units",
    "plot_rotation", "plot_type", "current_style_sheet",
    "standard_scale_type", "shade_plot_mode",
    "shade_plot_resolution_level", "shade_plot_custom_dpi", "unit_factor",
    "paper_image_origin_x", "paper_image_origin_y",
]

LAYOUT_ONLY_ATTRS = [
    "name", "layout_flags", "taborder", "limmin", "limmax",
    "insert_base", "extmin", "extmax", "elevation", "ucs_origin",
    "ucs_xaxis", "ucs_yaxis", "ucs_type",
]

LAYOUT_2D = {"limmin", "limmax"}

REMAP = {
    "plot_paper_units": "intrange:0:3",
    "plot_rotation": "intrange:0:4",
    "plot_type": "intrange:0:6",
    "standard_scale_type": "intrange:0:33",
    "shade_plot_mode": "intrange:0:4",
    "shade_plot_resolution_level": "intrange:0:6",
    "shade_plot_custom_dpi": "intrange:100:32768",
    "ucs_type": "intrange:0:7",
}

FIXERS = {
    "_return_default": "default",
    "fit_shade_plot_custom_dpi": "fitint:100:32768",
}


def layout_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_plot_settings, acdb_layout)
    schema = {}
    for name in LAYOUT_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = FIXERS.get(fixer_kind, fixer_kind)
        if fixer_kind == "_fixer":
            fixer_kind = {
                "shade_plot_custom_dpi": "fitint:100:32768",
            }.get(name, fixer_kind)
        validator = dxfattrib.validator
        validator_name = (
            None if validator is None else getattr(validator, "__name__", None)
        )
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


def layout_session(text, dxfattribs, steps) -> list:
    entity = (
        DXFLayout.from_text(text)
        if text is not None
        else DXFLayout.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in LAYOUT_NAMES:
                    value = entity.dxf.get(name, None)
                    if name in LAYOUT_2D:
                        view[name] = _freeze2d(value)
                    else:
                        view[name] = _freeze(value)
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
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


LAYOUT_CASES = [
    {
        "id": "load-r2000",
        "ty": "layout",
        "text": LAYOUT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-defaults",
        "ty": "layout",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "below-gate",
        "ty": "layout",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def layout_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "layout",
        "dxftype": "LAYOUT",
        "schema": layout_schema(),
        "mapping": {str(k): v for k, v in merged_layout_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbPlotSettings", "attrs": PLOT_ATTRS},
            {"marker": "AcDbLayout", "attrs": LAYOUT_ONLY_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_layout_matches_python_oracle(tmp_path):
    for case in LAYOUT_CASES:
        assert_parity(
            [layout_payload(case)],
            lambda c: layout_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
