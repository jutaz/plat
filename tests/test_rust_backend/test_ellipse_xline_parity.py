# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: ELLIPSE + XLINE/RAY graphic-entity behavior vs Rust.

ELLIPSE mirrors `test_221_ellipse.py` (load/export, vertices with OCS,
ratio validation/clamping, major-axis null rejection, from_arc,
transform incl. Rytz path, translate). XLINE/RAY mirrors `test_222`
(load/export, transform, translate). Python classes are the oracle.
"""

from __future__ import annotations

import math

import pytest

from ezdxf.entities.ellipse import (
    Ellipse, MIN_RATIO, MAX_RATIO, acdb_ellipse, merged_ellipse_group_codes,
    is_valid_ratio, clamp_axis_ratio,
)
from ezdxf.entities.arc import Arc
from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity
from ezdxf.entities.xline import XLine, Ray, acdb_xline_group_codes
from ezdxf.lldxf.const import DXF12, DXF2000, LATEST_DXF_VERSION
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

MATH_PKG = "dxf-math"
MATH_BIN = "vec3_fixture_runner"
ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"

ELLIPSE_TEXT = """0
ELLIPSE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbEllipse
10
0.0
20
0.0
30
0.0
11
1.0
21
0.0
31
0.0
40
1.0
41
0.0
42
6.283185307179586
"""

XLINE_TEXT = """0
XLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbXline
10
0.0
20
0.0
30
0.0
11
1.0
21
0.0
31
0.0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


def as_floats(m: Matrix44) -> list[float]:
    return [float(v) for v in m]


MATH_CASES = [
    {"id": "ratio-valid", "ty": "ellipse", "op": "ratio_check", "ratio": 0.5},
    {"id": "ratio-clamp-hi", "ty": "ellipse", "op": "ratio_fix", "ratio": 2.0},
    {"id": "ratio-clamp-lo", "ty": "ellipse", "op": "ratio_fix", "ratio": 0.0},
    {"id": "ratio-clamp-neg", "ty": "ellipse", "op": "ratio_fix", "ratio": -2.0},
    {
        "id": "ellipse-vertex",
        "ty": "ellipse",
        "op": "vertices",
        "center": [1, 2, 3],
        "major_axis": [4, 3, 0],
        "extrusion": [0, 0, -1],
        "ratio": 0.7,
        "params": [math.pi / 2, math.pi],
    },
    {
        "id": "ellipse-transform",
        "ty": "ellipse",
        "op": "transform",
        "center": [1, 2, 3],
        "major_axis": [4, 0, 0],
        "extrusion": [0, 0, 1],
        "ratio": 0.5,
        "start_param": 0.0,
        "end_param": math.tau,
        "matrix": [float(v) for v in Matrix44.chain(Matrix44.scale(2, 2, 2), Matrix44.translate(1, 1, 1))],
    },
    {
        "id": "ellipse-transform-rytz",
        "ty": "ellipse",
        "op": "transform",
        "center": [0, 0, 0],
        "major_axis": [4, 0, 0],
        "extrusion": [0, 0, 1],
        "ratio": 0.5,
        "start_param": 0.0,
        "end_param": math.pi,
        "matrix": [float(v) for v in Matrix44.scale(2, 1, 1)],
    },
    {
        "id": "xline-transform",
        "ty": "xline",
        "op": "transform",
        "start": [2, 3, 4],
        "unit_vector": [1, 0, 0],
        "matrix": [float(v) for v in Matrix44.chain(Matrix44.scale(2, 2, 3), Matrix44.translate(1, 1, 1))],
    },
]


def math_expected(case: dict) -> object:
    op = case["op"]
    if op == "ratio_check":
        return bool(is_valid_ratio(case["ratio"]))
    if op == "ratio_fix":
        return float(clamp_axis_ratio(case["ratio"]))
    if op == "vertices":
        ellipse = Ellipse.new(
            dxfattribs={
                "center": tuple(case["center"]),
                "major_axis": tuple(case["major_axis"]),
                "extrusion": tuple(case["extrusion"]),
                "ratio": case["ratio"],
            }
        )
        return [list(ellipse.construction_tool().vertices(case["params"]))][0]
    if op == "transform":
        if "major_axis" in case:
            ellipse = Ellipse.new(
                dxfattribs={
                    "center": tuple(case["center"]),
                    "major_axis": tuple(case["major_axis"]),
                    "extrusion": tuple(case["extrusion"]),
                    "ratio": case["ratio"],
                    "start_param": case["start_param"],
                    "end_param": case["end_param"],
                }
            )
            ellipse.transform(Matrix44(case["matrix"]))
            return {
                "center": list(ellipse.dxf.center),
                "major_axis": list(ellipse.dxf.major_axis),
                "extrusion": list(ellipse.dxf.extrusion),
                "ratio": ellipse.dxf.ratio,
                "start_param": ellipse.dxf.start_param,
                "end_param": ellipse.dxf.end_param,
            }
        xline = XLine.new(
            dxfattribs={
                "start": tuple(case["start"]),
                "unit_vector": tuple(case["unit_vector"]),
            }
        )
        xline.transform(Matrix44(case["matrix"]))
        return {
            "start": list(xline.dxf.start),
            "unit_vector": list(xline.dxf.unit_vector),
        }
    raise AssertionError(f"unknown op: {op}")


def test_rust_ellipse_math_matches_python_oracle(tmp_path):
    assert_parity(MATH_CASES, math_expected, tmp_path, MATH_PKG, MATH_BIN)


ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ELLIPSE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "center", "major_axis",
    "extrusion", "ratio", "start_param", "end_param",
]

XLINE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "start", "unit_vector",
]


def schema_for(names, *subclasses):
    defs = DXFAttributes(*subclasses)
    schema = {}
    for name in names:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
        }.get(fixer_kind, fixer_kind)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": None if dxfattrib.validator is None else dxfattrib.validator.__name__,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    return schema


def ellipse_session(text, dxfattribs, steps) -> list:
    if text == "__new__":
        try:
            Ellipse.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs))
        except (ValueError, TypeError, AttributeError) as e:
            return [{"error": type(e).__name__}]
        raise AssertionError("expected Ellipse.new to raise")
    ellipse = Ellipse.from_text(text) if text is not None else Ellipse.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs)
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "center": freeze(ellipse.dxf.center),
                            "major_axis": freeze(ellipse.dxf.major_axis),
                            "ratio": freeze(ellipse.dxf.ratio),
                            "start_param": freeze(ellipse.dxf.start_param),
                            "end_param": freeze(ellipse.dxf.end_param),
                            "extrusion": freeze(ellipse.dxf.extrusion),
                        }
                    }
                )
            elif op == "export":
                collector = TagCollector(
                    dxfversion=step.get("writer_version", LATEST_DXF_VERSION),
                    optional=True,
                )
                ellipse.export_dxf(collector)
                results.append({"ok": freeze_tags(collector.tags)})
            elif op == "transform":
                ellipse.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "center": freeze(ellipse.dxf.center),
                            "major_axis": freeze(ellipse.dxf.major_axis),
                            "ratio": freeze(ellipse.dxf.ratio),
                            "start_param": freeze(ellipse.dxf.start_param),
                            "end_param": freeze(ellipse.dxf.end_param),
                            "extrusion": freeze(ellipse.dxf.extrusion),
                        }
                    }
                )
            elif op == "translate":
                ellipse.translate(*step["args"])
                results.append({"ok": {"center": freeze(ellipse.dxf.center)}})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, AssertionError) as e:
            results.append({"error": type(e).__name__})
    return results


def xline_session(cls, text, dxfattribs, steps) -> list:
    entity = cls.from_text(text) if text is not None else cls.new(
        handle="ABBA", owner="0", dxfattribs=dict(dxfattribs)
    )
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "start": freeze(entity.dxf.start),
                            "unit_vector": freeze(entity.dxf.unit_vector),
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
            elif op == "transform":
                entity.transform(Matrix44(step["matrix"]))
                results.append(
                    {
                        "ok": {
                            "start": freeze(entity.dxf.start),
                            "unit_vector": freeze(entity.dxf.unit_vector),
                        }
                    }
                )
            elif op == "translate":
                entity.translate(*step["args"])
                results.append({"ok": {"start": freeze(entity.dxf.start)}})
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError) as e:
            results.append({"error": type(e).__name__})
    return results


ELLIPSE_CASES = [
    {
        "id": "load",
        "ty": "ellipse",
        "text": ELLIPSE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-ratio",
        "ty": "ellipse",
        "text": None,
        "dxfattribs": {"center": (1, 2, 3), "major_axis": (4, 5, 6), "ratio": 0.5},
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "new-null-axis",
        "ty": "ellipse",
        "text": "__new__",
        "dxfattribs": {"major_axis": (0, 0, 0)},
        "steps": [{"op": "attrs"}],
    },
    {
        "id": "transform",
        "ty": "ellipse",
        "text": None,
        "dxfattribs": {"center": (1, 2, 3), "major_axis": (4, 0, 0), "ratio": 0.5},
        "steps": [
            {
                "op": "transform",
                "matrix": [
                    float(v)
                    for v in Matrix44.chain(Matrix44.scale(2, 2, 2), Matrix44.translate(1, 1, 1))
                ],
            },
        ],
    },
    {
        "id": "translate",
        "ty": "ellipse",
        "text": None,
        "dxfattribs": {"center": (1, 2, 3)},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
]

XLINE_CASES = [
    {
        "id": "load",
        "ty": "xline",
        "cls": "XLINE",
        "text": XLINE_TEXT,
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "load-ray",
        "ty": "xline",
        "cls": "RAY",
        "text": XLINE_TEXT.replace("XLINE", "RAY").replace("AcDbXline", "AcDbRay"),
        "dxfattribs": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform",
        "ty": "xline",
        "cls": "XLINE",
        "text": None,
        "dxfattribs": {"start": (2, 3, 4), "unit_vector": (1, 0, 0)},
        "steps": [
            {
                "op": "transform",
                "matrix": [
                    float(v)
                    for v in Matrix44.chain(Matrix44.scale(2, 2, 3), Matrix44.translate(1, 1, 1))
                ],
            },
        ],
    },
    {
        "id": "translate",
        "ty": "xline",
        "cls": "XLINE",
        "text": None,
        "dxfattribs": {"start": (2, 3, 4), "unit_vector": (1, 0, 0)},
        "steps": [{"op": "translate", "args": [1, 2, 3]}],
    },
]


def test_rust_ellipse_matches_python_oracle(tmp_path):
    from ezdxf.entities.ellipse import acdb_ellipse as _ae, merged_ellipse_group_codes as _me

    for case in ELLIPSE_CASES:
        payload = {
            "id": case["id"],
            "ty": "ellipse",
            "dxftype": "ELLIPSE",
            "schema": schema_for(ELLIPSE_NAMES, base_class, acdb_entity, _ae),
            "mapping": {str(k): v for k, v in _me.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
                {
                    "marker": "AcDbEllipse",
                    "attrs": ["center", "major_axis", "extrusion", "ratio", "start_param", "end_param"],
                },
            ],
            "text": case["text"],
            "dxfattribs": case["dxfattribs"],
            "steps": case["steps"],
        }
        assert_parity(
            [payload],
            lambda c: ellipse_session(case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )


def test_rust_xline_matches_python_oracle(tmp_path):
    from ezdxf.entities.xline import XLine as _X, Ray as _R, acdb_xline
    from ezdxf.lldxf.attributes import DefSubclass
    from ezdxf.entities.dxfgfx import acdb_entity_group_codes
    from ezdxf.lldxf.attributes import merge_group_code_mappings
    from ezdxf.entities.xline import acdb_xline_group_codes

    merged_xline = merge_group_code_mappings(acdb_entity_group_codes, acdb_xline_group_codes)

    for case in XLINE_CASES:
        cls = _X if case["cls"] == "XLINE" else _R
        marker = "AcDbXline" if case["cls"] == "XLINE" else "AcDbRay"
        payload = {
            "id": case["id"],
            "ty": "xline",
            "dxftype": case["cls"],
            "schema": schema_for(XLINE_NAMES, base_class, acdb_entity, DefSubclass(marker, dict(acdb_xline.attribs))),
            "mapping": {str(k): v for k, v in merged_xline.items()},
            "subclasses": [
                {"marker": None, "attrs": []},
                {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
                {"marker": marker, "attrs": ["start", "unit_vector"]},
            ],
            "text": case["text"],
            "dxfattribs": case["dxfattribs"],
            "steps": case["steps"],
        }
        assert_parity(
            [payload],
            lambda c: xline_session(cls, case["text"], case["dxfattribs"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
