# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: 3DFACE / WIPEOUTVARIABLES / OLE2FRAME / SPATIAL_FILTER /
PLOTSETTINGS behavior evaluated against Rust.

- 3DFACE (AcDbFace: vtx0-3 + invisible_edges; export auto-fills
  vtx3=vtx2; DXF12, no gate).
- WIPEOUTVARIABLES (AcDbWipeoutVariables: frame scalar, R2000 gate).
- OLE2FRAME (AcDbOle2Frame opaque side storage incl. binary 310
  runs, re-emitted verbatim; fresh entities carry no payload; R2000
  gate).
- SPATIAL_FILTER (AcDbFilter + AcDbSpatialFilter markers; boundary
  vertices + two matrices as side storage; conditional 72/40 and
  73/41 tags; R2000 gate; missing subclass loads defaults).
- PLOTSETTINGS (AcDbPlotSettings flat scalars shared with LAYOUT;
  shade_plot_handle loads but is never exported; R2000 gate).
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.image import (
    WipeoutVariables,
    acdb_wipeout_variables,
    acdb_wipeout_variables_group_codes,
)
from ezdxf.entities.layout import (
    PlotSettings,
    acdb_plot_settings,
    acdb_plot_settings_group_codes,
)
from ezdxf.entities.oleframe import OLE2Frame
from ezdxf.entities.solid import (
    Face3d,
    acdb_entity,
    acdb_entity_group_codes,
    acdb_face,
    merged_face_group_codes,
)
from ezdxf.entities.spatial_filter import (
    SpatialFilter,
    acdb_filter,
    acdb_spatial_filter,
    acdb_spatial_filter_group_codes,
)
from ezdxf.lldxf.const import (
    DXF12,
    DXF2007,
    DXFValueError,
    LATEST_DXF_VERSION,
)
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Vec2

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

FACE_TEXT = """0
3DFACE
5
ABBA
330
0
100
AcDbEntity
8
0
100
AcDbFace
10
1.0
20
2.0
30
3.0
11
4.0
21
5.0
31
6.0
12
7.0
22
8.0
32
9.0
70
5
"""

WV_TEXT = """0
WIPEOUTVARIABLES
5
ABBA
330
0
100
AcDbWipeoutVariables
70
1
"""

OLE_TEXT = """0
OLE2FRAME
5
ABBA
330
0
100
AcDbEntity
8
0
100
AcDbOle2Frame
3
TEST
10
1.0
20
2.0
30
0.0
70
1
310
AABB
"""

SF_TEXT = """0
SPATIAL_FILTER
5
ABBA
330
0
100
AcDbFilter
100
AcDbSpatialFilter
70
2
10
1.0
20
2.0
10
3.0
20
4.0
210
0.0
220
0.0
230
1.0
11
5.0
21
6.0
31
0.0
71
1
72
1
40
2.5
73
0
41
0.0
""" + "40\n1.0\n" * 24

PS_TEXT = """0
PLOTSETTINGS
5
ABBA
330
0
100
AcDbPlotSettings
1
A3
4
A3
40
7.5
70
688
"""

FACE_ATTRS = ["vtx0", "vtx1", "vtx2", "vtx3", "invisible_edges"]
ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]
WV_ATTRS = ["frame"]
SF_ATTRS = [
    "extrusion", "origin", "is_clipping_enabled",
    "has_front_clipping_plane", "front_clipping_plane_distance",
    "has_back_clipping_plane", "back_clipping_plane_distance",
]
PS_ATTRS = [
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
PS_REMAP = {
    "plot_paper_units": "intrange:0:3",
    "plot_rotation": "intrange:0:4",
    "plot_type": "intrange:0:6",
    "standard_scale_type": "intrange:0:33",
    "shade_plot_mode": "intrange:0:4",
    "shade_plot_resolution_level": "intrange:0:6",
    "shade_plot_custom_dpi": "intrange:100:32768",
}


def _freeze(value):
    if hasattr(value, "x") and hasattr(value, "y"):
        parts = [value.x, value.y]
        if hasattr(value, "z"):
            parts.append(value.z)
        return parts
    if isinstance(value, Vec2):
        return [value.x, value.y]
    if isinstance(value, (list, tuple)):
        return list(value)
    return value


def _schema(subclasses, names, remap=None, fixmap=None) -> dict:
    defs = DXFAttributes(base_class, *subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {"_return_default": "default", "fix_lineweight": "lineweight"}.get(
            fixer_kind, fixer_kind
        )
        if fixer_kind == "_fixer" and fixmap:
            fixer_kind = fixmap.get(name, fixer_kind)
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


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


def face_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = Face3d.from_text(text)
    else:
        entity = Face3d.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "vtx0": _freeze(entity.dxf.vtx0),
                            "vtx1": _freeze(entity.dxf.vtx1),
                            "vtx2": _freeze(entity.dxf.vtx2),
                            "vtx3": _freeze(entity.dxf.vtx3)
                            if entity.dxf.hasattr("vtx3")
                            else None,
                            "invisible_edges": _freeze(
                                entity.dxf.get("invisible_edges", None)
                            ),
                            "has_vtx3": entity.dxf.hasattr("vtx3"),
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


def wv_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = WipeoutVariables.from_text(text)
    else:
        entity = WipeoutVariables.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append({"ok": {"frame": _freeze(entity.dxf.get("frame", None))}})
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


def ole_session(text, steps) -> list:
    if text is not None:
        entity = OLE2Frame.from_text(text)
    else:
        entity = OLE2Frame.new(handle="ABBA", owner="0")
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                payload = (
                    freeze_tags(entity.acdb_ole2frame)
                    if entity.acdb_ole2frame is not None
                    else None
                )
                results.append({"ok": {"payload": payload}})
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


def sf_session(text, steps) -> list:
    entity = SpatialFilter.from_text(text)
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            name: _freeze(entity.dxf.get(name, None))
                            for name in SF_ATTRS
                        }
                        | {
                            "boundary": [
                                [v.x, v.y] for v in entity.boundary_vertices
                            ],
                            "inverse_insert": [
                                list(entity.inverse_insert_matrix.get_row(i))
                                for i in range(4)
                            ],
                            "transform": [
                                list(entity.transform_matrix.get_row(i))
                                for i in range(4)
                            ],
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


def ps_session(text, dxfattribs, steps) -> list:
    if text is not None:
        entity = PlotSettings.from_text(text)
    else:
        entity = PlotSettings.new(
            handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {})
        )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                view = {
                    "handle": entity.dxf.get("handle", None),
                    "owner": entity.dxf.get("owner", None),
                }
                view.update(
                    {name: _freeze(entity.dxf.get(name, None)) for name in PS_ATTRS}
                )
                view["shade_plot_handle"] = _freeze(
                    entity.dxf.get("shade_plot_handle", None)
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


MISC_CASES = [
    {
        "id": "load-face3d",
        "ty": "face3d",
        "dxftype": "3DFACE",
        "text": FACE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-face3d-autofill",
        "ty": "face3d",
        "dxftype": "3DFACE",
        "text": None,
        "dxfattribs": {"vtx0": [1, 2, 3]},
        "steps": [
            {"op": "attrs"},
            {"op": "export", "writer_version": DXF2007},
            {"op": "attrs"},
        ],
    },
    {
        "id": "face3d-r12",
        "ty": "face3d",
        "dxftype": "3DFACE",
        "text": FACE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-wipeoutvars",
        "ty": "wipeoutvars",
        "dxftype": "WIPEOUTVARIABLES",
        "text": WV_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-wipeoutvars-fixed",
        "ty": "wipeoutvars",
        "dxftype": "WIPEOUTVARIABLES",
        "text": None,
        "dxfattribs": {"frame": 2},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "wipeoutvars-below-gate",
        "ty": "wipeoutvars",
        "dxftype": "WIPEOUTVARIABLES",
        "text": WV_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-ole2frame",
        "ty": "ole2frame",
        "dxftype": "OLE2FRAME",
        "text": OLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-ole2frame-empty",
        "ty": "ole2frame",
        "dxftype": "OLE2FRAME",
        "text": None,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "ole2frame-below-gate",
        "ty": "ole2frame",
        "dxftype": "OLE2FRAME",
        "text": OLE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-spatialfilter",
        "ty": "spatialfilter",
        "dxftype": "SPATIAL_FILTER",
        "text": SF_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "spatialfilter-below-gate",
        "ty": "spatialfilter",
        "dxftype": "SPATIAL_FILTER",
        "text": SF_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
    {
        "id": "load-plotsettings",
        "ty": "plotsettings",
        "dxftype": "PLOTSETTINGS",
        "text": PS_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "new-plotsettings-defaults",
        "ty": "plotsettings",
        "dxftype": "PLOTSETTINGS",
        "text": None,
        "dxfattribs": {},
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2007}],
    },
    {
        "id": "plotsettings-below-gate",
        "ty": "plotsettings",
        "dxftype": "PLOTSETTINGS",
        "text": PS_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "export", "writer_version": DXF12}],
    },
]


def obj_payload(case: dict) -> dict:
    ty = case["ty"]
    if ty == "face3d":
        schema = _schema([acdb_entity, acdb_face], ENTITY_ATTRS + FACE_ATTRS)
        codes = _merge_codes(
            acdb_entity_group_codes, merged_face_group_codes
        )
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbFace", "attrs": FACE_ATTRS},
        ]
    elif ty == "wipeoutvars":
        schema = _schema([acdb_wipeout_variables], WV_ATTRS)
        codes = _merge_codes(acdb_wipeout_variables_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbWipeoutVariables", "attrs": WV_ATTRS},
        ]
    elif ty == "ole2frame":
        schema = _schema([acdb_entity], ENTITY_ATTRS)
        codes = _merge_codes(acdb_entity_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
        ]
    elif ty == "spatialfilter":
        schema = _schema([acdb_filter, acdb_spatial_filter], SF_ATTRS)
        codes = _merge_codes(acdb_spatial_filter_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbFilter", "attrs": []},
            {"marker": "AcDbSpatialFilter", "attrs": SF_ATTRS},
        ]
    else:
        schema = _schema(
            [acdb_plot_settings],
            PS_ATTRS + ["shade_plot_handle"],
            remap=PS_REMAP,
            fixmap={"shade_plot_custom_dpi": "fitint:100:32768"},
        )
        codes = _merge_codes(acdb_plot_settings_group_codes)
        markers = [
            {"marker": None, "attrs": []},
            {"marker": "AcDbPlotSettings", "attrs": PS_ATTRS},
        ]
    return {
        "id": case["id"],
        "ty": ty,
        "dxftype": case["dxftype"],
        "schema": schema,
        "mapping": {str(k): v for k, v in codes.items()},
        "subclasses": markers,
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "steps": case["steps"],
    }


def obj_session(case: dict) -> list:
    ty = case["ty"]
    if ty == "face3d":
        return face_session(case["text"], case["dxfattribs"], case["steps"])
    if ty == "wipeoutvars":
        return wv_session(case["text"], case["dxfattribs"], case["steps"])
    if ty == "ole2frame":
        return ole_session(case["text"], case["steps"])
    if ty == "spatialfilter":
        return sf_session(case["text"], case["steps"])
    return ps_session(case["text"], case["dxfattribs"], case["steps"])


def test_rust_miscobj_match_oracle(tmp_path):
    for case in MISC_CASES:
        assert_parity(
            [obj_payload(case)],
            lambda c: obj_session(case),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
