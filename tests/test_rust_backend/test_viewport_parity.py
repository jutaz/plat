# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: VIEWPORT behavior evaluated against Rust.

Scoped to the VIEWPORT entity: R2000 load/export (AcDbViewport
subclass, flat scalars, 331 frozen-layer side storage), fresh-entity
defaults, R2007 attrs. No custom transform on the oracle. Python
`Viewport` is the oracle. Frozen-layer export needs a document and
post_load_hook resolution is out of scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.viewport import (
    Viewport,
    acdb_viewport,
    acdb_viewport_group_codes,
)
from ezdxf.lldxf.const import DXF2000, DXF2007, DXFValueError, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

SUBCLASS_MARKER = "AcDbViewport"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_viewport_codes = _merge_codes(acdb_entity_group_codes, acdb_viewport_group_codes)

VIEWPORT_R2000 = """0
VIEWPORT
5
0
330
0
100
AcDbEntity
67
1
8
VIEWPORTS
100
AcDbViewport
10
1.0
20
2.0
30
0.0
40
100.0
41
50.0
68
2
69
2
12
5.0
22
5.0
13
0.0
23
0.0
14
0.1
24
0.1
15
0.1
25
0.1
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
42
50.0
43
0.0
44
0.0
45
2.0
50
0.0
51
0.0
72
100
90
32864
331
AB
331
CD
1

281
0
71
0
74
0
110
0.0
120
0.0
130
0.0
111
1.0
121
0.0
131
0.0
112
0.0
122
1.0
132
0.0
79
0
146
0.0
"""

VIEWPORT_NAMES = [
    "handle", "owner", "paperspace", "layer", "color", "linetype",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "center", "width", "height",
    "status", "id", "view_center_point", "snap_base_point", "snap_spacing",
    "grid_spacing", "view_direction_vector", "view_target_point",
    "perspective_lens_length", "front_clip_plane_z_value",
    "back_clip_plane_z_value", "view_height", "snap_angle",
    "view_twist_angle", "circle_zoom", "flags", "clipping_boundary_handle",
    "plot_style_name", "render_mode", "ucs_per_viewport", "ucs_icon",
    "ucs_origin", "ucs_x_axis", "ucs_y_axis", "ucs_handle",
    "base_ucs_handle", "ucs_ortho_type", "elevation", "shade_plot_mode",
    "grid_frequency", "background_handle", "shade_plot_handle",
    "visual_style_handle", "default_lighting_flag", "default_lighting_type",
    "view_brightness", "view_contrast", "ambient_light_color_1",
    "ambient_light_color_2", "ambient_light_color_3", "sun_handle",
    "ref_vp_object_1", "ref_vp_object_2", "ref_vp_object_3",
    "ref_vp_object_4",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBVIEWPORT_ATTRS = [
    "center", "width", "height", "status", "id", "view_center_point",
    "snap_base_point", "snap_spacing", "grid_spacing",
    "view_direction_vector", "view_target_point", "perspective_lens_length",
    "front_clip_plane_z_value", "back_clip_plane_z_value", "view_height",
    "snap_angle", "view_twist_angle", "circle_zoom", "flags",
    "clipping_boundary_handle", "plot_style_name", "render_mode",
    "ucs_per_viewport", "ucs_icon", "ucs_origin", "ucs_x_axis",
    "ucs_y_axis", "ucs_handle", "base_ucs_handle", "ucs_ortho_type",
    "elevation", "shade_plot_mode", "grid_frequency", "background_handle",
    "shade_plot_handle", "visual_style_handle", "default_lighting_flag",
    "default_lighting_type", "view_brightness", "view_contrast",
    "ambient_light_color_1", "ambient_light_color_2",
    "ambient_light_color_3", "sun_handle", "ref_vp_object_1",
    "ref_vp_object_2", "ref_vp_object_3", "ref_vp_object_4",
]


def viewport_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_viewport)
    schema = {}
    for name in VIEWPORT_NAMES:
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
            validator_name = {
                "render_mode": "intrange:0:7",
                "ucs_ortho_type": "intrange:0:7",
                "shade_plot_mode": "intrange:0:4",
            }.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    try:
        from ezdxf.math import Vec2

        if isinstance(value, Vec2):
            return [value.x, value.y]
    except ImportError:
        pass
    return value


def viewport_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = Viewport.from_text(text)
    else:
        entity = Viewport.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "center": freeze(entity.dxf.center),
                            "width": entity.dxf.width,
                            "height": entity.dxf.height,
                            "status": entity.dxf.status,
                            "id": entity.dxf.id,
                            "view_height": entity.dxf.view_height,
                            "flags": entity.dxf.flags,
                            "render_mode": entity.dxf.render_mode,
                            "frozen": list(entity.frozen_layers),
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


VIEWPORT_CASES = [
    {
        "id": "load-r2000",
        "ty": "viewport",
        "dxftype": "VIEWPORT",
        "marker": SUBCLASS_MARKER,
        "text": VIEWPORT_R2000,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "new-defaults",
        "ty": "viewport",
        "dxftype": "VIEWPORT",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-r2007",
        "ty": "viewport",
        "dxftype": "VIEWPORT",
        "marker": SUBCLASS_MARKER,
        "text": None,
        "dxfattribs": {"view_brightness": 50.0, "default_lighting_type": 1},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
]


def viewport_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "viewport",
        "dxftype": case["dxftype"],
        "marker": case["marker"],
        "schema": viewport_schema(),
        "mapping": {str(k): v for k, v in merged_viewport_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": SUBCLASS_MARKER, "attrs": ACDBVIEWPORT_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def test_rust_viewport_matches_python_oracle(tmp_path):
    for case in VIEWPORT_CASES:
        assert_parity(
            [viewport_payload(case)],
            lambda c: viewport_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
