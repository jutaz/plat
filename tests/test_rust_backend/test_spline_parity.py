# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: SPLINE behavior evaluated against Rust.

Mirrors `test_226_spline.py`: load/export (AcDbSpline subclass, side
storage for control/fit points + knots + weights, callback counts
72/73/74 from storage, null-tangent load filtering), closed flag,
transform (WCS points through the matrix, direction remap of
tangents/extrusion). Python `Spline` is the oracle. Fit-point
construction and audit paths need heavier machinery and are out of
scope.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.spline import Spline, acdb_spline, acdb_spline_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION, DXFStructureError
from ezdxf.lldxf.tagwriter import TagCollector
from ezdxf.math import Matrix44, Vec3

from ._bridge import assert_parity
from ._tags import freeze_tags

ENTITY_PKG = "dxf-entity"
ENTITY_BIN = "entity_runner"


def _merge_codes(*maps):
    merged = {}
    for m in maps:
        for code, name in m.items():
            merged.setdefault(code, name)
    return merged


merged_spline_codes = _merge_codes(acdb_entity_group_codes, acdb_spline_group_codes)

SPLINE_R2000 = """0
SPLINE
5
0
330
0
100
AcDbEntity
8
0
100
AcDbSpline
70
0
71
3
72
6
73
4
74
0
40
0.0
40
0.0
40
0.0
40
1.0
40
1.0
40
1.0
10
0.0
20
0.0
30
0.0
10
1.0
20
0.0
30
0.0
10
2.0
20
0.0
30
0.0
10
3.0
20
0.0
30
0.0
"""

SPLINE_NO_SUBCLASS = """0
SPLINE
5
0
330
0
100
AcDbEntity
8
0
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


SPLINE_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "flags", "degree",
    "knot_tolerance", "control_point_tolerance", "fit_tolerance",
    "start_tangent", "end_tangent", "extrusion",
]

ENTITY_ATTRS = [
    "paperspace", "layer", "linetype", "material_handle", "color",
    "lineweight", "ltscale", "invisible", "true_color", "color_name",
    "transparency", "plotstyle_enum", "plotstyle_handle", "shadow_mode",
    "visualstyle_handle",
]

ACDBSPLINE_ATTRS = [
    "flags", "degree", "knot_tolerance", "control_point_tolerance",
    "fit_tolerance", "start_tangent", "end_tangent", "extrusion",
]


def spline_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_spline)
    schema = {}
    for name in SPLINE_NAMES:
        dxfattrib = defs.get(name)
        assert dxfattrib is not None, name
        fixer = dxfattrib.fixer
        fixer_kind = None if fixer is None else getattr(fixer, "__name__", None)
        fixer_kind = {
            "_return_default": "default",
            "fix_lineweight": "lineweight",
            "clamp_axis_ratio": "clamp_ratio",
            "fix_one_line_text": "fix_text",
        }.get(fixer_kind, fixer_kind)
        validator = dxfattrib.validator
        validator_name = None if validator is None else getattr(validator, "__name__", None)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    # n_knots/n_control_points/n_fit_points are callbacks: readable, not
    # writeable. Dropped from the Rust schema; the runner reports counts
    # from side storage like the oracle getters.
    for cb in ("n_knots", "n_control_points", "n_fit_points"):
        schema.pop(cb, None)
    return schema


def spline_session(text, dxfattribs, data, steps) -> list:
    if text is not None:
        try:
            entity = Spline.from_text(text)
        except DXFStructureError as e:
            return [{"error": type(e).__name__} for _ in steps]
    else:
        entity = Spline.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if data is not None:
            entity.control_points = data.get("control_points", [])
            entity.fit_points = data.get("fit_points", [])
            entity.knots = data.get("knots", [])
            entity.weights = data.get("weights", [])
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "flags": freeze(entity.dxf.flags),
                            "degree": freeze(entity.dxf.degree),
                            "closed": bool(entity.closed),
                            "n_knots": entity.knot_count(),
                            "n_control": entity.control_point_count(),
                            "n_fit": entity.fit_point_count(),
                            "has_start_tangent": entity.dxf.hasattr("start_tangent"),
                            "has_end_tangent": entity.dxf.hasattr("end_tangent"),
                        }
                    }
                )
            elif op == "data":
                results.append(
                    {
                        "ok": {
                            "control": [[float(v) for v in p] for p in entity.control_points],
                            "fit": [[float(v) for v in p] for p in entity.fit_points],
                            "knots": [float(v) for v in entity.knots],
                            "weights": [float(v) for v in entity.weights],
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
                            "control": [[float(v) for v in p] for p in entity.control_points],
                            "start_tangent": freeze(entity.dxf.get("start_tangent", None)),
                            "extrusion": freeze(entity.dxf.extrusion),
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


SPLINE_CASES = [
    {
        "id": "load-r2000",
        "ty": "spline",
        "text": SPLINE_R2000,
        "dxfattribs": None,
        "data": None,
        "steps": [{"op": "attrs"}, {"op": "data"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "missing-subclass",
        "ty": "spline",
        "text": SPLINE_NO_SUBCLASS,
        "dxfattribs": None,
        "data": None,
        "steps": [{"op": "attrs"}, {"op": "data"}],
    },
    {
        "id": "new-weighted",
        "ty": "spline",
        "text": None,
        "dxfattribs": {"degree": 3, "flags": 4},
        "data": {
            "control_points": [[0, 0, 0], [1, 1, 0], [2, 0, 0]],
            "knots": [0, 0, 0, 1, 1, 1],
            "weights": [1, 2, 1],
        },
        "steps": [{"op": "attrs"}, {"op": "data"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "new-fit-tangents",
        "ty": "spline",
        "text": None,
        "dxfattribs": {"start_tangent": [1, 0, 0], "end_tangent": [0, 1, 0]},
        "data": {
            "fit_points": [[0, 0, 0], [5, 0, 0]],
        },
        "steps": [{"op": "attrs"}, {"op": "data"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-scale",
        "ty": "spline",
        "text": None,
        "dxfattribs": {"start_tangent": [1, 0, 0]},
        "data": {"control_points": [[0, 0, 0], [1, 1, 0]]},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def spline_payload(case: dict) -> dict:
    payload = {
        "id": case["id"],
        "ty": "spline",
        "dxftype": "SPLINE",
        "schema": spline_schema(),
        "mapping": {str(k): v for k, v in merged_spline_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbSpline", "attrs": ACDBSPLINE_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "data": case["data"],
        "steps": case["steps"],
    }
    return payload


def test_rust_spline_matches_python_oracle(tmp_path):
    for case in SPLINE_CASES:
        assert_parity(
            [spline_payload(case)],
            lambda c: spline_session(case["text"], case["dxfattribs"], case["data"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
