# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: HELIX behavior evaluated against Rust.

HELIX extends SPLINE with an AcDbHelix subclass: load/export (spline
side storage + helix axis params), transform (spline remap plus WCS
axis_base_point/axis_vector/start_point and radius rescale). Python
`Helix` is the oracle.
"""

from __future__ import annotations

import pytest

from ezdxf.entities.dxfentity import DXFAttributes, base_class
from ezdxf.entities.dxfgfx import acdb_entity, acdb_entity_group_codes
from ezdxf.entities.spline import acdb_spline, acdb_spline_group_codes
from ezdxf.entities.helix import Helix, acdb_helix, acdb_helix_group_codes
from ezdxf.lldxf.const import DXF2000, DXFValueError, LATEST_DXF_VERSION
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


merged_helix_codes = _merge_codes(
    acdb_entity_group_codes, acdb_spline_group_codes, acdb_helix_group_codes
)

HELIX_R2000 = """0
HELIX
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
0
73
0
74
0
100
AcDbHelix
90
29
91
63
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
12
0.0
22
0.0
32
1.0
40
2.0
41
3.0
42
4.0
290
1
280
1
"""


def freeze(value):
    if isinstance(value, Vec3):
        return [value.x, value.y, value.z]
    return value


HELIX_NAMES = [
    "handle", "owner", "layer", "color", "linetype", "paperspace",
    "material_handle", "lineweight", "ltscale", "invisible", "true_color",
    "color_name", "transparency", "plotstyle_enum", "plotstyle_handle",
    "shadow_mode", "visualstyle_handle", "flags", "degree",
    "knot_tolerance", "control_point_tolerance", "fit_tolerance",
    "start_tangent", "end_tangent", "extrusion",
    "major_release_number", "maintenance_release_number", "axis_base_point",
    "start_point", "axis_vector", "radius", "turns", "turn_height",
    "handedness", "constrain",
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

ACDBHELIX_ATTRS = [
    "major_release_number", "maintenance_release_number", "axis_base_point",
    "start_point", "axis_vector", "radius", "turns", "turn_height",
    "handedness", "constrain",
]


def helix_schema() -> dict:
    defs = DXFAttributes(base_class, acdb_entity, acdb_spline, acdb_helix)
    schema = {}
    for name in HELIX_NAMES:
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
            validator_name = {"constrain": "valign:0:4"}.get(name, validator_name)
        schema[name] = {
            "code": dxfattrib.code,
            "default": freeze(dxfattrib.default),
            "optional": bool(dxfattrib.optional),
            "xtype": None if dxfattrib.xtype is None else dxfattrib.xtype.name,
            "validator": validator_name,
            "fixer": fixer_kind,
            "dxfversion": dxfattrib.dxfversion,
        }
    for cb in ("n_knots", "n_control_points", "n_fit_points"):
        schema.pop(cb, None)
    return schema


def helix_session(text, dxfattribs, data, steps) -> list:
    if text is not None:
        entity = Helix.from_text(text)
    else:
        entity = Helix.new(handle="ABBA", owner="0", dxfattribs=dict(dxfattribs or {}))
        if data is not None:
            entity.control_points = data.get("control_points", [])
            entity.knots = data.get("knots", [])
    results = []
    for step in steps:
        op = step["op"]
        try:
            if op == "attrs":
                results.append(
                    {
                        "ok": {
                            "radius": freeze(entity.dxf.radius),
                            "turns": freeze(entity.dxf.turns),
                            "turn_height": freeze(entity.dxf.turn_height),
                            "axis_base_point": freeze(entity.dxf.axis_base_point),
                            "axis_vector": freeze(entity.dxf.axis_vector),
                            "n_control": entity.control_point_count(),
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
                            "axis_base_point": freeze(entity.dxf.axis_base_point),
                            "axis_vector": freeze(entity.dxf.axis_vector),
                            "start_point": freeze(entity.dxf.start_point),
                            "radius": freeze(entity.dxf.radius),
                            "control": [[float(v) for v in p] for p in entity.control_points],
                        }
                    }
                )
            else:
                raise AssertionError(f"unknown op: {op}")
        except (ValueError, TypeError, AttributeError, DXFValueError) as e:
            results.append({"error": type(e).__name__})
    return results


HELIX_CASES = [
    {
        "id": "load-r2000",
        "ty": "helix",
        "text": HELIX_R2000,
        "dxfattribs": None,
        "data": None,
        "steps": [{"op": "attrs"}, {"op": "export", "writer_version": DXF2000}],
    },
    {
        "id": "transform-translate",
        "ty": "helix",
        "text": None,
        "dxfattribs": {"radius": 2.0},
        "data": {"control_points": [[2, 0, 0], [0, 2, 4]], "knots": [0, 0, 1, 1]},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.translate(1, 2, 3)]},
        ],
    },
    {
        "id": "transform-scale",
        "ty": "helix",
        "text": None,
        "dxfattribs": {"radius": 2.0},
        "data": {"control_points": [[2, 0, 0], [0, 2, 4]], "knots": [0, 0, 1, 1]},
        "steps": [
            {"op": "transform", "matrix": [float(v) for v in Matrix44.scale(2, 2, 2)]},
        ],
    },
]


def helix_payload(case: dict) -> dict:
    return {
        "id": case["id"],
        "ty": "helix",
        "dxftype": "HELIX",
        "schema": helix_schema(),
        "mapping": {str(k): v for k, v in merged_helix_codes.items()},
        "subclasses": [
            {"marker": None, "attrs": []},
            {"marker": "AcDbEntity", "attrs": ENTITY_ATTRS},
            {"marker": "AcDbSpline", "attrs": ACDBSPLINE_ATTRS},
            {"marker": "AcDbHelix", "attrs": ACDBHELIX_ATTRS},
        ],
        "text": case["text"],
        "dxfattribs": case["dxfattribs"],
        "data": case["data"],
        "steps": case["steps"],
    }


def test_rust_helix_matches_python_oracle(tmp_path):
    for case in HELIX_CASES:
        assert_parity(
            [helix_payload(case)],
            lambda c: helix_session(case["text"], case["dxfattribs"], case["data"], case["steps"]),
            tmp_path, ENTITY_PKG, ENTITY_BIN,
        )
