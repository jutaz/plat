# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VISUALSTYLE behavior evaluated against Rust.

Scoped to VISUALSTYLE: 35 flat scalars in oracle export order
(description first, internal_use_only_flag/291 last), optional
291-anchored acad xdata tail re-emitted verbatim after the scalars,
R2000 export gate, missing-subclass structure error. Python
`VisualStyle` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.visualstyle import (
    VisualStyle,
    acdb_visualstyle,
    acdb_visualstyle_group_codes,
)
from ezdxf.lldxf.const import DXF12, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

VISUALSTYLE_ATTRS = [
    "description", "style_type", "face_lighting_model",
    "face_lighting_quality", "face_color_mode", "face_modifiers",
    "face_opacity_level", "face_specular_level", "color1", "color2",
    "face_style_mono_color", "edge_style_model", "edge_style",
    "edge_intersection_color", "edge_obscured_color",
    "edge_obscured_linetype", "edge_intersection_linetype",
    "edge_crease_angle", "edge_modifiers", "edge_color",
    "edge_opacity_level", "edge_width", "edge_overhang", "edge_jitter",
    "edge_silhouette_color", "edge_silhouette_width", "edge_halo_gap",
    "edge_isoline_count", "edge_hide_precision", "edge_style_apply",
    "style_display_settings", "brightness", "shadow_type", "unknown1",
    "internal_use_only_flag",
]

VISUALSTYLE_TEXT = """0
VISUALSTYLE
5
ABBA
330
0
100
AcDbVisualStyle
2
Realistic
70
8
71
2
72
1
73
1
90
0
40
0.8
41
0.5
62
7
63
7
421
16777215
74
2
91
0
64
7
65
7
75
0
175
0
42
0.0
92
0
66
7
43
1.0
76
50
77
0
78
0
67
7
79
100
170
0
171
4
290
0
174
0
93
0
44
0.0
173
0
177
0
291
0
"""

VISUALSTYLE_XDATA_TEXT = (
    VISUALSTYLE_TEXT
    + """70
2
62
7
420
16777215
176
1
90
1
176
1
"""
)

REMAP = {
    "style_type": "intrange:0:28",
    "face_lighting_model": "intrange:0:4",
    "face_lighting_quality": "intrange:0:4",
    "face_color_mode": "intrange:0:6",
    "face_modifiers": "intrange:0:1",
    "edge_style_model": "intrange:0:3",
}


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def visualstyle_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_visualstyle)
    schema = {}
    for name in ["handle", "owner"] + VISUALSTYLE_ATTRS:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default"}.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        if validator_name == "_validator":
            validator_name = REMAP.get(name, validator_name)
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


def visualstyle_session(text, dxfattribs, steps) -> list:
    entity = (
        VisualStyle.from_text(text)
        if text is not None
        else VisualStyle.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {}
                for name in VISUALSTYLE_ATTRS:
                    view[name] = entity.dxf.get(name, None)
                view["xdata"] = (
                    None
                    if entity.acad_xdata is None
                    else freeze_tags(entity.acad_xdata)
                )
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


VISUALSTYLE_CASES = [
    {
        "id": "load-vstyle",
        "ty": "visualstyle",
        "dxftype": "VISUALSTYLE",
        "text": VISUALSTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "load-xdata",
        "ty": "visualstyle",
        "dxftype": "VISUALSTYLE",
        "text": VISUALSTYLE_XDATA_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-defaults",
        "ty": "visualstyle",
        "dxftype": "VISUALSTYLE",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "below-gate",
        "ty": "visualstyle",
        "dxftype": "VISUALSTYLE",
        "text": VISUALSTYLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def visualstyle_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "visualstyle",
        "dxftype": case["dxftype"],
        "schema": visualstyle_schema(),
        "mapping": {
            str(k): v for k, v in _merge_codes(acdb_visualstyle_group_codes).items()
        },
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbVisualStyle", "attrs": VISUALSTYLE_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_visualstyle_matches_python_oracle(tmp_path):
    for case in VISUALSTYLE_CASES:
        assert_parity(
            [visualstyle_payload(case)],
            lambda c: visualstyle_session(
                case["text"], case["dxfattribs"], case["steps"]
            ),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
